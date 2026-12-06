//! Wasm conversions for the bounded text-copy workflow.
use crate::{
    boundary::{self as b, Failure, Paths, Record},
    host::Wire,
    program::Hooks,
};
use js_sys::{Array, JsString, Reflect, Uint8Array};
use rocx::{Result, editor_demo as demo};
use wasm_bindgen::{JsCast, JsValue};

pub(crate) const HOOKS: Hooks = Hooks {
    operations: &[
        ("editorDemoSample", (sample, Paths::Package)),
        ("editorDemoOpenDocx", (open_docx, Paths::Package)),
        ("editorDemoExportDocx", (export_docx, Paths::Package)),
        (
            "editorDemoPreservingLeadingTitle",
            (preserving_leading_title, Paths::Package),
        ),
        (
            "editorDemoSamePackagePayloads",
            (same_package_payloads, Paths::Package),
        ),
    ],
    ..Hooks::EMPTY
};

fn model(model: demo::TextModel) -> JsValue {
    let paragraphs = model
        .paragraphs
        .into_iter()
        .map(JsValue::from)
        .collect::<Array>();
    b::record(&[
        ("title", model.title.into()),
        ("paragraphs", paragraphs.into()),
    ])
}

fn sample(_: &Wire) -> Result<JsValue> {
    Ok(model(demo::sample()))
}

fn bytes(input: &Wire, field: &str) -> Result<Vec<u8>> {
    let record = Record::new(input, "", &["bytes", "left", "right"])?;
    let view = record.get(field)?.js();
    crate::copy_byte_view(&view, Some(demo::MAX_DOCX))
        .map(|bytes| bytes.to_vec())
        .map_err(|e| Failure::invalid(field, String::from(e.message())))
}

fn open_docx(input: &Wire) -> Result<JsValue> {
    Ok(model(demo::open_docx(&bytes(input, "bytes")?)?))
}

fn preserving_leading_title(input: &Wire) -> Result<JsValue> {
    Ok(demo::preserving_leading_title(&bytes(input, "bytes")?)?.into())
}

fn same_package_payloads(input: &Wire) -> Result<JsValue> {
    Ok(demo::same_package_payloads(&bytes(input, "left")?, &bytes(input, "right")?)?.into())
}

fn export_docx(input: &Wire) -> Result<JsValue> {
    let record = Record::new(input, "", &["title", "paragraphs"])?;
    let paragraphs = record.get("paragraphs")?;
    let array = paragraphs.js();
    if !Array::is_array(&array) {
        return Err(Failure::invalid("paragraphs", "expected an array"));
    }
    let length = Reflect::get(&array, &"length".into())
        .map_err(|cause| Failure::host("cannot read array length", cause))?;
    let length = b::u64_number(&Wire::new(length), "paragraphs.length")?;
    if length > demo::MAX_PARAGRAPHS as u64 {
        return Err(Failure::invalid(
            "paragraphs",
            "At most 2000 paragraphs are supported.",
        ));
    }
    let mut remaining = demo::MAX_JSON;
    let mut text = |value: &Wire, path: &str| -> Result<String> {
        let js = value.js();
        if !js.is_string() {
            return Err(Failure::invalid(path, "expected a string"));
        }
        if js.unchecked_ref::<JsString>().length() as usize > remaining {
            return Err(Failure::invalid(
                path,
                "DOCX text exceeds the editor size limit.",
            ));
        }
        let text = b::string(value, path)?;
        remaining = remaining
            .checked_sub(text.len())
            .ok_or_else(|| Failure::invalid(path, "DOCX text exceeds the editor size limit."))?;
        Ok(text)
    };
    let title = text(&record.get("title")?, "title")?;
    let paragraphs = (0..length)
        .map(|index| {
            let key = index.to_string();
            text(
                &b::member(&array, &key, "paragraphs")?,
                &format!("paragraphs[{index}]"),
            )
        })
        .collect::<Result<_>>()?;
    let docx = demo::export_docx(&demo::TextModel { title, paragraphs })?;
    Ok(Uint8Array::from(docx.as_slice()).into())
}
