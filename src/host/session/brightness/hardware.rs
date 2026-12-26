//! Native backlight access. All COM objects and physical monitor handles are
//! acquired on the worker and released there, including on partial failures.
use super::*;
use windows::{
    Win32::{
        Devices::Display::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Variant::VARIANT,
            Wmi::*,
        },
    },
    core::BSTR,
};
struct Physical(Vec<PHYSICAL_MONITOR>);
impl Drop for Physical {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyPhysicalMonitors(&self.0);
        }
    }
}
impl Physical {
    fn open(h: HMONITOR) -> Option<Self> {
        unsafe {
            let mut count = 0;
            GetNumberOfPhysicalMonitorsFromHMONITOR(h, &mut count).ok()?;
            if !(1..=32).contains(&count) {
                return None;
            }
            let mut list = vec![PHYSICAL_MONITOR::default(); count as usize];
            GetPhysicalMonitorsFromHMONITOR(h, &mut list).ok()?;
            Some(Self(list))
        }
    }
}

const LUMINANCE: u8 = 0x10;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Protocol {
    HighLevel,
    Vcp,
}
fn read(h: HANDLE) -> Option<(Protocol, Scale)> {
    unsafe {
        let (mut min, mut value, mut max) = (0, 0, 0);
        if GetMonitorBrightness(h, &mut min, &mut value, &mut max) != 0
            && let Some(range) = Scale::new(min, value, max)
        {
            return Some((Protocol::HighLevel, range));
        }
        if GetVCPFeatureAndVCPFeatureReply(h, LUMINANCE, None, &mut value, Some(&mut max)) != 0 {
            return Scale::new(0, value, max).map(|r| (Protocol::Vcp, r));
        }
        None
    }
}
fn ddc(h: HANDLE, wanted: Option<u8>) -> (Option<u8>, &'static str, bool) {
    let Some((proto, range)) = read(h) else {
        return (None, "DDC/CI", wanted.is_some());
    };
    let label = if proto == Protocol::HighLevel {
        "DDC/CI"
    } else {
        "DDC/CI (VCP 10)"
    };
    let Some(target) = wanted else {
        return (Some(range.pct()), label, false);
    };
    let raw = range.raw(target);
    if range.current == raw {
        return (Some(range.pct()), label, false);
    }
    let ok = unsafe {
        match proto {
            Protocol::HighLevel => SetMonitorBrightness(h, raw),
            Protocol::Vcp => SetVCPFeature(h, LUMINANCE, raw),
        }
    } != 0;
    if !ok {
        return (Some(range.pct()), label, true);
    }
    // A successful transport does not guarantee a change, for example in HDR.
    let mut actual = range.pct();
    for delay in [75, 180] {
        std::thread::sleep(Duration::from_millis(delay));
        if let Some((_, r)) = read(h) {
            actual = r.pct();
            if actual.abs_diff(target) <= 1 || r.current == raw {
                return (Some(actual), label, false);
            }
        }
    }
    (Some(actual), label, true)
}

fn get(row: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut v = VARIANT::default();
    unsafe {
        row.Get(name, 0, &mut v, None, None)?;
    }
    Ok(v)
}
fn text(row: &IWbemClassObject, name: PCWSTR) -> Result<String> {
    Ok(BSTR::try_from(&get(row, name)?)?.to_string())
}
struct Internal {
    service: IWbemServices,
    panels: Vec<(String, u8)>,
}
fn rows(service: &IWbemServices, sql: &str) -> Result<Vec<IWbemClassObject>> {
    let q = unsafe {
        service.ExecQuery(
            &"WQL".into(),
            &sql.into(),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )?
    };
    let mut out = Vec::new();
    loop {
        let mut obj = [None];
        let mut n = 0;
        unsafe {
            q.Next(1500, &mut obj, &mut n).ok()?;
        }
        if let Some(o) = obj[0].take() {
            out.push(o);
        } else {
            break;
        }
    }
    Ok(out)
}
impl Internal {
    fn connect() -> Result<Self> {
        let service = unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let empty = BSTR::new();
            locator.ConnectServer(
                &BSTR::from(r"ROOT\WMI"),
                &empty,
                &empty,
                &empty,
                0,
                &empty,
                None,
            )?
        };
        // Use the calling user for local WMI queries as well as method calls.
        unsafe {
            use windows::Win32::System::Com::*;
            const RPC_C_AUTHN_WINNT: u32 = 10;
            const RPC_C_AUTHZ_NONE: u32 = 0;
            CoSetProxyBlanket(
                &service,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
        }
        let panels = Self::levels(&service)?;
        Ok(Self { service, panels })
    }
    fn levels(service: &IWbemServices) -> Result<Vec<(String, u8)>> {
        let mut panels = Vec::new();
        for obj in rows(
            service,
            "SELECT InstanceName,CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE",
        )? {
            let id = text(&obj, w!("InstanceName"))?;
            let value = u32::try_from(&get(&obj, w!("CurrentBrightness"))?)?;
            if value <= 100 {
                panels.push((id, value as u8));
            }
        }
        Ok(panels)
    }
    fn params(&self, level: u8) -> Result<IWbemClassObject> {
        unsafe {
            let mut class = None;
            self.service.GetObject(
                &"WmiMonitorBrightnessMethods".into(),
                WBEM_GENERIC_FLAG_TYPE(0),
                None,
                Some(&mut class),
                None,
            )?;
            let mut signature = None;
            class.ok_or(E_FAIL)?.GetMethod(
                w!("WmiSetBrightness"),
                0,
                &mut signature,
                std::ptr::null_mut(),
            )?;
            let args = signature.ok_or(E_FAIL)?.SpawnInstance(0)?;
            args.Put(w!("Timeout"), 0, &VARIANT::from(0i32), 0)?;
            args.Put(w!("Brightness"), 0, &VARIANT::from(level), 0)?;
            Ok(args)
        }
    }
    fn set(&self, id: &str, level: u8) -> Result<u8> {
        let args = self.params(level.min(100))?;
        for obj in rows(
            &self.service,
            "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE",
        )? {
            if !text(&obj, w!("InstanceName"))?.eq_ignore_ascii_case(id) {
                continue;
            }
            let path = BSTR::from(text(&obj, w!("__RELPATH"))?.as_str());
            let mut out = None;
            unsafe {
                self.service.ExecMethod(
                    &path,
                    &"WmiSetBrightness".into(),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    &args,
                    Some(&mut out),
                    None,
                )?;
            }
            if let Some(obj) = out
                && u32::try_from(&get(&obj, w!("ReturnValue"))?)? != 0
            {
                return Err(E_FAIL.into());
            }
            for delay in [80, 180] {
                std::thread::sleep(Duration::from_millis(delay));
                if let Some((_, value)) = Self::levels(&self.service)?
                    .into_iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(id))
                    && (delay > 80 || value.abs_diff(level) <= 1)
                {
                    return Ok(value);
                }
            }
        }
        Err(E_FAIL.into())
    }
}

fn wide(data: &[u16]) -> String {
    String::from_utf16_lossy(&data[..data.iter().position(|&n| n == 0).unwrap_or(data.len())])
}
fn interface(h: HMONITOR) -> Option<String> {
    unsafe {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(h, &mut info.monitorInfo).as_bool() {
            return None;
        }
        let mut dd = DISPLAY_DEVICEW {
            cb: size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        if !EnumDisplayDevicesW(
            PCWSTR(info.szDevice.as_ptr()),
            0,
            &mut dd,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
        .as_bool()
        {
            return None;
        }
        let path = wide(&dd.DeviceID);
        let key = path
            .strip_prefix(r"\\?\")?
            .split("#{")
            .next()?
            .replace('#', r"\");
        (!key.is_empty()).then_some(key)
    }
}

pub(super) fn scan(pending: &Requests, diagnostic: bool) -> Vec<Reading> {
    let screens = enumerate().unwrap_or_default();
    let apt = platform::Apartment::new().ok();
    let wmi = apt.as_ref().and_then(|_| Internal::connect().ok());
    let mut found = vec![];
    for (i, display) in screens.iter().enumerate() {
        let h = unsafe { MonitorFromRect(&display.rect, MONITOR_DEFAULTTONULL) };
        if h.is_invalid() {
            continue;
        }
        let key = interface(h).unwrap_or_else(|| format!("monitor-{i}-{:p}", h.0));
        if let Some(conn) = &wmi
            && let Some((id, value)) = conn.panels.iter().find(|(id, _)| matches_panel(&key, id))
        {
            let asked = pending.get(&key).copied();
            let result = if let Some(level) = asked {
                if level == *value {
                    Ok(*value)
                } else {
                    conn.set(id, level)
                }
            } else {
                Ok(*value)
            };
            let mut failed = result.is_err();
            if diagnostic {
                // Validate provider metadata and argument types without invoking a setter.
                failed |= conn.params(*value).is_err()
                    || !rows(
                        &conn.service,
                        "SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE",
                    )
                    .unwrap_or_default()
                    .iter()
                    .any(|o| {
                        text(o, w!("InstanceName")).is_ok_and(|v| v.eq_ignore_ascii_case(id))
                            && text(o, w!("__RELPATH")).is_ok()
                    });
            }
            let actual = result.unwrap_or(*value);
            failed |= asked.is_some_and(|target| actual == *value && target.abs_diff(actual) > 1);
            found.push(Reading {
                key,
                display: i,
                value: Some(actual),
                protocol: "WMI",
                failed,
            });
        } else if let Some(physical) = Physical::open(h) {
            for (index, p) in physical.0.iter().enumerate() {
                let key = format!("{key}:{index}");
                let (value, protocol, failed) = ddc(p.hPhysicalMonitor, pending.get(&key).copied());
                found.push(Reading {
                    key,
                    display: i,
                    value,
                    protocol,
                    failed,
                });
            }
        } else {
            found.push(Reading {
                key,
                display: i,
                value: None,
                protocol: "DDC/CI",
                failed: false,
            });
        }
    }
    found
}
