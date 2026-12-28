//! The only VARIANT union accesses used by the ActiveX adapter.
use super::{
    CadResult,
    scan::{ATTRIBUTE_LIMIT, Bounds, MAX_TEXT_BYTES},
};
use windows::{
    Win32::System::{
        Com::{FADF_DISPATCH, FADF_UNKNOWN, FADF_VARIANT, IDispatch, SAFEARRAY},
        Ole::{
            SafeArrayCreateVector, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize,
            SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayGetVartype, SafeArrayPutElement,
        },
        Variant::*,
    },
    core::{IUnknown, Interface},
};

const BAD_ARRAY: &str = "AutoCAD 返回的属性或坐标数组格式不正确。";
const BAD_OBJECT: &str = "AutoCAD 对象无法访问，请确认当前图纸和选区仍可用。";

pub(super) fn dispatch(value: &VARIANT) -> CadResult<IDispatch> {
    if value.vt() == VT_UNKNOWN {
        IUnknown::try_from(value)
            .and_then(|obj| obj.cast())
            .map_err(|_| BAD_OBJECT.into())
    } else {
        IDispatch::try_from(value).map_err(|_| BAD_OBJECT.into())
    }
}

pub(super) fn string(value: &VARIANT) -> CadResult<String> {
    if value.vt() != VT_BSTR {
        return Err("AutoCAD 没有返回文字内容。".into());
    }
    // SAFETY: the tag is VT_BSTR. Borrow only until we copy the UTF-16 string.
    let text = unsafe { &value.Anonymous.Anonymous.Anonymous.bstrVal };
    if text.len() > MAX_TEXT_BYTES {
        return Err("图纸文字过长，请缩小读取范围。".into());
    }
    String::from_utf16(text).map_err(|_| "CAD 文字编码无效，请核对原图。".into())
}

fn array_len(lo: i32, hi: i32) -> CadResult<usize> {
    usize::try_from(i64::from(hi) - i64::from(lo) + 1).map_err(|_| BAD_ARRAY.into())
}

fn array_kind(tag: VARENUM, width: usize, actual: Option<VARENUM>) -> CadResult<VARENUM> {
    let kind = VARENUM(tag.0 & !VT_ARRAY.0);
    let size = match kind {
        VT_R8 => size_of::<f64>(),
        VT_DISPATCH => size_of::<Option<IDispatch>>(),
        VT_UNKNOWN => size_of::<Option<IUnknown>>(),
        VT_VARIANT => size_of::<VARIANT>(),
        _ => return Err(BAD_ARRAY.into()),
    };
    if tag != (VT_ARRAY | kind) || width != size || actual.unwrap_or(VT_R8) != kind {
        return Err(BAD_ARRAY.into());
    }
    Ok(kind)
}

struct Array<'a> {
    _owner: &'a VARIANT,
    raw: *mut SAFEARRAY,
    kind: VARENUM,
    lower: i32,
    len: usize,
}

impl<'a> Array<'a> {
    fn read(value: &'a VARIANT) -> CadResult<Option<Self>> {
        let tag = value.vt();
        if ![VT_R8, VT_DISPATCH, VT_UNKNOWN, VT_VARIANT]
            .iter()
            .any(|t| tag == (VT_ARRAY | *t))
        {
            return Err(BAD_ARRAY.into());
        }
        // SAFETY: VT_ARRAY without VT_BYREF is a direct SAFEARRAY pointer. The
        // owner is held for the entire read, the system owns the descriptor.
        unsafe {
            let raw = value.Anonymous.Anonymous.Anonymous.parray;
            if raw.is_null() {
                return Ok(None);
            }
            if SafeArrayGetDim(raw) != 1 {
                return Err(BAD_ARRAY.into());
            }
            let flags = (*raw).fFeatures;
            let actual = match flags & (FADF_DISPATCH | FADF_UNKNOWN | FADF_VARIANT) {
                FADF_DISPATCH => Some(VT_DISPATCH),
                FADF_UNKNOWN => Some(VT_UNKNOWN),
                FADF_VARIANT => Some(VT_VARIANT),
                none if none.0 == 0 => {
                    // Legacy numeric arrays sometimes have no VARTYPE in the descriptor.
                    SafeArrayGetVartype(raw).ok()
                }
                _ => return Err(BAD_ARRAY.into()),
            };
            let kind = array_kind(tag, SafeArrayGetElemsize(raw) as usize, actual)?;
            let lower = SafeArrayGetLBound(raw, 1).map_err(|_| BAD_ARRAY)?;
            let upper = SafeArrayGetUBound(raw, 1).map_err(|_| BAD_ARRAY)?;
            Ok(Some(Self {
                _owner: value,
                raw,
                kind,
                lower,
                len: array_len(lower, upper)?,
            }))
        }
    }

    // SAFETY: T must be exactly the Rust representation of self.kind. All calls
    // below check that type, not just the size, before passing the output buffer.
    unsafe fn get<T: Default>(&self, offset: usize) -> CadResult<T> {
        if offset >= self.len {
            return Err(BAD_ARRAY.into());
        }
        let i = self
            .lower
            .checked_add(i32::try_from(offset).map_err(|_| BAD_ARRAY)?)
            .ok_or(BAD_ARRAY)?;
        let mut result = T::default();
        // SafeArrayGetElement copies VARIANTs and AddRefs interfaces for the caller.
        unsafe { SafeArrayGetElement(self.raw, &i, (&raw mut result).cast()) }
            .map_err(|_| BAD_ARRAY)?;
        Ok(result)
    }
}

pub(super) fn attributes(value: &VARIANT, limit: usize) -> CadResult<Vec<IDispatch>> {
    if matches!(value.vt(), VT_EMPTY | VT_NULL) {
        return Ok(vec![]);
    }
    let Some(array) = Array::read(value)? else {
        return Ok(vec![]);
    };
    if array.len > limit {
        return Err(ATTRIBUTE_LIMIT.into());
    }
    let mut attrs = Vec::with_capacity(array.len);
    for i in 0..array.len {
        // SAFETY: Array::read verified the element type and width, and our
        // extraction types below match the three supported COM representations.
        let attribute = unsafe {
            match array.kind {
                VT_DISPATCH => array.get::<Option<IDispatch>>(i)?.ok_or(BAD_OBJECT)?,
                VT_UNKNOWN => array
                    .get::<Option<IUnknown>>(i)?
                    .ok_or(BAD_OBJECT)?
                    .cast()
                    .map_err(|_| BAD_OBJECT)?,
                VT_VARIANT => dispatch(&array.get::<VARIANT>(i)?)?,
                _ => return Err(BAD_ARRAY.into()),
            }
        };
        attrs.push(attribute);
    }
    Ok(attrs)
}

fn point(value: &VARIANT) -> CadResult<[f64; 3]> {
    let array = Array::read(value)?.ok_or(BAD_ARRAY)?;
    if array.kind != VT_R8 || array.len != 3 {
        return Err(BAD_ARRAY.into());
    }
    // SAFETY: the array contains exactly three doubles, including nonzero lower bounds.
    unsafe {
        Ok([
            array.get::<f64>(0)?,
            array.get::<f64>(1)?,
            array.get::<f64>(2)?,
        ])
    }
}

pub(super) fn bounding_box(
    invoke: impl FnOnce(&mut [VARIANT]) -> CadResult<VARIANT>,
) -> CadResult<Bounds> {
    fn output(value: &mut VARIANT) -> VARIANT {
        let mut result = VARIANT::default();
        // SAFETY: create a borrowed [out] VARIANT*. The pointee outlives the
        // synchronous call. VT_BYREF prevents double release by VariantClear.
        unsafe {
            let inner = &mut *result.Anonymous.Anonymous;
            inner.vt = VT_VARIANT | VT_BYREF;
            inner.Anonymous.pvarVal = value;
        }
        result
    }
    let mut lo = VARIANT::default();
    let mut hi = VARIANT::default();
    invoke(&mut [output(&mut lo), output(&mut hi)])?;
    Ok(Bounds(point(&lo)?, point(&hi)?))
}

pub(super) fn zoom_point(coords: [f64; 3]) -> CadResult<VARIANT> {
    let mut value = VARIANT::default();
    // SAFETY: ownership passes immediately to the VARIANT. Its Drop releases
    // the SAFEARRAY even if a write fails halfway through construction.
    unsafe {
        let raw = SafeArrayCreateVector(VT_R8, 0, 3);
        if raw.is_null() {
            return Err("无法分配 CAD 视图坐标。".into());
        }
        let inner = &mut *value.Anonymous.Anonymous;
        inner.vt = VT_ARRAY | VT_R8;
        inner.Anonymous.parray = raw;
        for (index, coordinate) in coords.iter().enumerate() {
            SafeArrayPutElement(raw, &(index as i32), std::ptr::from_ref(coordinate).cast())
                .map_err(|_| BAD_ARRAY)?;
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_bounds_size_and_type_before_copying_an_array_element() {
        assert_eq!(array_len(-3, -1).unwrap(), 3);
        assert_eq!(array_len(5, 4).unwrap(), 0);
        assert!(array_len(10, 2).is_err());
        assert!(array_kind(VT_ARRAY | VT_R8, 8, Some(VT_R8)).is_ok());
        assert!(array_kind(VT_ARRAY | VT_DISPATCH, 1, None).is_err());
        assert!(array_kind(VT_ARRAY | VT_DISPATCH, size_of::<IDispatch>(), None).is_err());
        assert!(array_kind(VT_ARRAY | VT_VARIANT, size_of::<VARIANT>(), None).is_err());
        assert!(array_kind(VT_ARRAY | VT_R8, 8, None).is_ok());
        assert!(array_kind(VT_ARRAY | VT_DISPATCH, size_of::<IDispatch>(), Some(VT_R8)).is_err());
        assert!(array_kind(VT_ARRAY | VT_R8 | VT_BYREF, 8, Some(VT_R8)).is_err());
    }
}
