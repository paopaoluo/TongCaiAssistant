//! Late-bound Windows ActiveX access. The COM apartment, drawing and all
//! returned objects stay on the private worker. No type library is required.
use super::{
    CadResult,
    scan::{Annotation, Bounds, Document, Entity},
    values,
    worker::Watch,
};
use windows::Win32::{
    Foundation::*,
    System::{
        Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
            DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, IDispatch,
        },
        Ole::GetActiveObject,
        Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_SZ, RegGetValueW},
        Variant::VARIANT,
    },
};
use windows::core::{GUID, HRESULT, IUnknown, Interface, PCWSTR};

const BUSY: &str = "AutoCAD 正忙，请先结束命令或关闭对话框，再重试。";
const NO_DOCUMENT: &str = "AutoCAD 没有可用的当前图纸，请先打开图纸。";
const NO_INSTANCE: &str = "未找到已运行的 AutoCAD。请先打开图纸，并确认两款软件以相同权限运行。";

fn failure(operation: &str, code: HRESULT) -> String {
    match code {
        RPC_E_CALL_REJECTED
        | RPC_E_SERVERCALL_RETRYLATER
        | RPC_E_SERVERCALL_REJECTED
        | RPC_E_CALL_CANCELED => BUSY.into(),
        RPC_E_DISCONNECTED
        | RPC_E_SERVER_DIED
        | RPC_E_SERVER_DIED_DNE
        | CO_E_OBJNOTCONNECTED
        | CO_E_SERVER_STOPPING
        | RPC_E_INVALID_OBJECT => "与 AutoCAD 的连接已断开，请确认原图仍打开后重试。".into(),
        E_ACCESSDENIED => "无法访问 AutoCAD，请确认两款软件以相同权限运行。".into(),
        _ if matches!(code.0 as u32, 0x8007_06BA | 0x8007_06BE | 0x8007_06BF) => {
            "与 AutoCAD 的连接已断开，请重新连接。".into()
        }
        _ if operation == "ActiveDocument" => NO_DOCUMENT.into(),
        _ => format!(
            "AutoCAD 的 {operation} 调用失败（0x{:08X}），请检查当前图纸。",
            code.0
        ),
    }
}

// The generic identifier is usually registered for the last-used version.
// 2027 is documented as .26.0 and can be registered under .26 on Windows.
const VERSIONS: &[&str] = &[
    "", ".26.0", ".26", ".25.1", ".25.0", ".25", ".24.3", ".24.2", ".24.1", ".24.0", ".24",
    ".23.1", ".23.0", ".23", ".22.0", ".22", ".21.0", ".21", ".20.1", ".20.0", ".20", ".19.1",
    ".19.0", ".19", ".18.2", ".18.1", ".18.0", ".18",
];

fn class_id(value: &str) -> Option<GUID> {
    let raw = value.trim();
    let guid = GUID::try_from(
        raw.strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .unwrap_or(raw),
    )
    .ok()?;
    (guid != GUID::zeroed()).then_some(guid)
}

fn registered_id(version: &str) -> Option<GUID> {
    // CLSIDFromProgID may insert a new OLE1 class when a version is missing.
    // Read only a REG_SZ from HKCR and parse the GUID locally instead.
    let key: Vec<_> = format!("AutoCAD.Application{version}\\CLSID\0")
        .encode_utf16()
        .collect();
    let mut buf = [0u16; 64];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: key is nul-terminated, size is in bytes and buf lives through the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CLASSES_ROOT,
            PCWSTR(key.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0)?;
    class_id(&String::from_utf16(&buf[..len]).ok()?)
}

fn first_running<T>(
    ids: impl IntoIterator<Item = GUID>,
    mut lookup: impl FnMut(GUID) -> Result<T, HRESULT>,
) -> CadResult<T> {
    let mut tried = Vec::new();
    for id in ids {
        if tried.contains(&id) {
            continue;
        }
        tried.push(id);
        match lookup(id) {
            Ok(value) => return Ok(value),
            Err(MK_E_UNAVAILABLE) => continue,
            Err(code) => return Err(failure("GetActiveObject", code)),
        }
    }
    Err(NO_INSTANCE.into())
}

struct Apartment;
impl Apartment {
    fn enter() -> CadResult<Self> {
        // SAFETY: private fresh worker. Both S_OK and S_FALSE must be balanced.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map_err(|e| failure("COM", e.code()))?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: initialized on this thread; dispatch references are dropped first.
        unsafe { CoUninitialize() }
    }
}

const USER_LOCALE: u32 = 0x0400;

fn active_object(id: GUID) -> Result<IUnknown, HRESULT> {
    let mut result = None;
    // SAFETY: GetActiveObject only queries the ROT. Its output is an
    // owned IUnknown on the initialized worker, or no object on failure.
    unsafe { GetActiveObject(&id, None, &mut result) }.map_err(|e| e.code())?;
    result.ok_or(MK_E_UNAVAILABLE)
}

pub(super) struct Object<'a> {
    raw: IDispatch,
    watch: &'a Watch,
}

impl<'a> Object<'a> {
    fn running(watch: &'a Watch) -> CadResult<Self> {
        let ids = VERSIONS.iter().filter_map(|v| registered_id(v));
        let app = first_running(ids, |id| {
            watch.tick().map_err(|_| RPC_E_CALL_CANCELED)?;
            active_object(id)
        })?;
        watch.tick()?;
        let raw = app.cast().map_err(|e| failure("IDispatch", e.code()))?;
        Ok(Self { raw, watch })
    }

    fn optional_id(&self, member: &'static str) -> CadResult<Option<i32>> {
        self.watch.tick()?;
        let name: Vec<_> = member.encode_utf16().chain([0]).collect();
        let mut id = 0;
        // SAFETY: one valid name, one output DISPID, IID_NULL for automation.
        let result = unsafe {
            self.raw.GetIDsOfNames(
                &GUID::zeroed(),
                &PCWSTR(name.as_ptr()),
                1,
                USER_LOCALE,
                &mut id,
            )
        };
        match result {
            Ok(()) => Ok(Some(id)),
            Err(e) if matches!(e.code(), DISP_E_UNKNOWNNAME | DISP_E_MEMBERNOTFOUND) => Ok(None),
            Err(e) => Err(failure(member, e.code())),
        }
    }

    fn id(&self, member: &'static str) -> CadResult<i32> {
        self.optional_id(member)?
            .ok_or_else(|| failure(member, DISP_E_UNKNOWNNAME))
    }

    // Arguments here are in the documented, natural order. IDispatch takes
    // positional arguments in reverse order, including [out] VARIANT pointers.
    fn invoke(
        &self,
        member: &'static str,
        id: i32,
        flags: DISPATCH_FLAGS,
        args: &mut [VARIANT],
    ) -> CadResult<VARIANT> {
        args.reverse();
        let mut params = DISPPARAMS::default();
        if !args.is_empty() {
            params.rgvarg = args.as_mut_ptr();
            params.cArgs = args.len() as u32;
        }
        let mut result = VARIANT::default();
        self.watch.tick()?;
        // SAFETY: params and its arguments remain live until the synchronous
        // call returns. Only getters and fixed methods are used. No named args.
        unsafe {
            self.raw.Invoke(
                id,
                &GUID::zeroed(),
                USER_LOCALE,
                flags,
                &params,
                Some(&mut result),
                None,
                None,
            )
        }
        .map_err(|e| failure(member, e.code()))?;
        self.watch.tick()?;
        Ok(result)
    }

    fn get(&self, key: &'static str) -> CadResult<VARIANT> {
        self.invoke(key, self.id(key)?, DISPATCH_PROPERTYGET, &mut [])
    }

    fn method(&self, key: &'static str, args: &mut [VARIANT]) -> CadResult<VARIANT> {
        self.invoke(key, self.id(key)?, DISPATCH_METHOD, args)
    }

    fn child(&self, value: VARIANT) -> CadResult<Self> {
        Ok(Self {
            raw: values::dispatch(&value)?,
            watch: self.watch,
        })
    }

    fn boolean(&self, key: &'static str) -> CadResult<bool> {
        bool::try_from(&self.get(key)?).map_err(|e| failure(key, e.code()))
    }

    fn integer(&self, key: &'static str) -> CadResult<i32> {
        i32::try_from(&self.get(key)?).map_err(|e| failure(key, e.code()))
    }

    fn idle(&self) -> CadResult<()> {
        if self.boolean("IsQuiescent")? {
            Ok(())
        } else {
            Err(BUSY.into())
        }
    }

    fn active_doc(&self) -> CadResult<Self> {
        let value = self.get("ActiveDocument")?;
        self.child(value).map_err(|_| NO_DOCUMENT.into())
    }

    fn identity(&self) -> CadResult<IUnknown> {
        self.raw.cast().map_err(|e| failure("IUnknown", e.code()))
    }
}

impl Entity for Object<'_> {
    fn kind(&self) -> CadResult<String> {
        values::string(&self.get("ObjectName")?)
    }
    fn text(&self) -> CadResult<String> {
        values::string(&self.get("TextString")?)
    }
    fn attribute_text(&self) -> CadResult<Annotation> {
        // Some older interfaces only expose TextString. Only absence of the
        // optional property is recoverable; a busy/disconnected server is not.
        const FLAG: &str = "MTextAttribute";
        if let Some(id) = self.optional_id(FLAG)? {
            let value = self.invoke(FLAG, id, DISPATCH_PROPERTYGET, &mut [])?;
            if bool::try_from(&value).map_err(|e| failure(FLAG, e.code()))? {
                return Ok(Annotation::MText(values::string(
                    &self.get("MTextAttributeContent")?,
                )?));
            }
        }
        Ok(Annotation::Plain(self.text()?))
    }
    fn has_attributes(&self) -> CadResult<bool> {
        self.boolean("HasAttributes")
    }
    fn attributes(&self, constant: bool, limit: usize) -> CadResult<Vec<Self>> {
        let member = if constant {
            "GetConstantAttributes"
        } else {
            "GetAttributes"
        };
        let value = self.method(member, &mut [])?;
        let attributes = values::attributes(&value, limit)?;
        Ok(attributes
            .into_iter()
            .map(|raw| Self {
                raw,
                watch: self.watch,
            })
            .collect())
    }
    fn bounds(&self) -> CadResult<Bounds> {
        values::bounding_box(|args| self.method("GetBoundingBox", args))
    }
}

pub(super) struct ActiveDrawing<'a> {
    app: Object<'a>,
    state: Object<'a>,
    doc: Object<'a>,
    identity: IUnknown,
    collection: Object<'a>,
    item_id: i32,
    selected: bool,
}

pub(super) fn with_drawing<T>(
    watch: &Watch,
    selected: bool,
    work: impl FnOnce(&ActiveDrawing<'_>) -> CadResult<T>,
) -> CadResult<T> {
    let _apartment = Apartment::enter()?;
    let app = Object::running(watch)?;
    let state = app.child(app.method("GetAcadState", &mut [])?)?;
    state.idle()?;
    let doc = app.active_doc()?;
    let identity = doc.identity()?;
    let scope = if selected {
        "PickfirstSelectionSet"
    } else {
        "ModelSpace"
    };
    let collection = doc.child(doc.get(scope)?)?;
    let item_id = collection.id("Item")?;
    let drawing = ActiveDrawing {
        app,
        state,
        doc,
        identity,
        collection,
        item_id,
        selected,
    };
    work(&drawing)
}

impl<'a> Document for ActiveDrawing<'a> {
    type Object = Object<'a>;

    fn name(&self) -> CadResult<String> {
        let name = values::string(&self.doc.get("Name")?)?;
        Ok(name
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .replace(char::is_control, " "))
    }

    fn selected(&self) -> bool {
        self.selected
    }

    fn count(&self) -> CadResult<usize> {
        usize::try_from(self.collection.integer("Count")?).map_err(|_| "CAD 对象数量无效。".into())
    }

    fn item(&self, index: usize) -> CadResult<Self::Object> {
        let key = i32::try_from(index).map_err(|_| "CAD 对象索引超出范围。")?;
        let value = self.collection.invoke(
            "Item",
            self.item_id,
            DISPATCH_METHOD | DISPATCH_PROPERTYGET,
            &mut [key.into()],
        )?;
        self.collection.child(value)
    }

    fn check_current(&self) -> CadResult<()> {
        self.state.idle()?;
        // Query canonical IUnknown on both sides. Names are not unique, and a
        // document can be closed and reopened under the same name mid-scan.
        if self.app.active_doc()?.identity()?.as_raw() != self.identity.as_raw() {
            return Err("当前 AutoCAD 图纸已切换，请重新读取。".into());
        }
        Ok(())
    }

    fn zoom(&self, area: Bounds) -> CadResult<()> {
        // AutoCAD can supply selections while hidden but refuses ZoomWindow
        // (DISP_E_EXCEPTION). Never make a user's window visible on their behalf.
        if !self.app.boolean("Visible")? {
            return Err("AutoCAD 主窗口当前不可见，请显示图纸窗口后再定位。".into());
        }
        // acModelSpace = 1. A floating viewport in a layout has ActiveSpace
        // acPaperSpace (0), with MSpace true while editing inside it.
        match self.doc.integer("ActiveSpace")? {
            1 => (),
            0 if self.doc.boolean("MSpace")? => (),
            _ => return Err("当前处于图纸空间，请先切到模型空间再定位。".into()),
        }
        let mut args = [values::zoom_point(area.0)?, values::zoom_point(area.1)?];
        let id = self.app.id("ZoomWindow")?;
        // Resolve the method before the last check to minimize the time between
        // verifying the active document and using the application viewport.
        self.check_current()?;
        self.app
            .invoke("ZoomWindow", id, DISPATCH_METHOD, &mut args)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_rot_lookup_uses_only_an_unregistered_test_guid() {
        // No registry lookup and no AutoCAD class ID. This exercises Windows'
        // real no-instance result in a separate worker without touching a drawing.
        let result = crate::worker::run(|_| {
            let _apartment = Apartment::enter()?;
            let synthetic = GUID::from_u128(0x724b1dc3_8842_47fd_b2c7_5162dcfb19b3);
            first_running([synthetic], active_object).map(|_| ())
        });
        assert_eq!(result.unwrap_err(), NO_INSTANCE);
    }

    #[test]
    fn rejects_ambiguous_registration_without_a_program_lookup() {
        assert!(class_id("{00000000-0000-0000-0000-000000000001}").is_some());
        for invalid in [
            "AutoCAD.Application",
            "",
            "00000000-0000-0000-0000-000000000000",
            "{malformed}",
        ] {
            assert!(class_id(invalid).is_none());
        }
    }
    #[test]
    fn missing_instance_never_creates_one_and_busy_is_not_retried() {
        let ids = [GUID::from_u128(1), GUID::from_u128(1), GUID::from_u128(2)];
        let mut tried = vec![];
        let absent = first_running::<u32>(ids, |id| {
            tried.push(id);
            Err(MK_E_UNAVAILABLE)
        });
        assert!(absent.unwrap_err().contains("运行"));
        assert_eq!(tried, [ids[0], ids[2]]);
        let busy = first_running(ids, |id| {
            if id == ids[0] {
                Err(RPC_E_SERVERCALL_RETRYLATER)
            } else {
                Ok(42)
            }
        });
        assert!(busy.unwrap_err().contains("忙"));
        assert!(failure("Item", RPC_E_DISCONNECTED).contains("断开"));
    }
}
