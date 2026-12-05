//! Python conversions for the bounded text-copy workflow.
use super::{PyAny, PyBytes, PyModule, PyValueError, rust_error};
use crate::editor_demo as demo;
use pyo3::{
    prelude::*,
    types::{PyDict, PyList, PyString},
};

fn model_object<'py>(py: Python<'py>, model: demo::TextModel) -> PyResult<Bound<'py, PyDict>> {
    let result = PyDict::new(py);
    result.set_item("title", model.title)?;
    result.set_item("paragraphs", model.paragraphs)?;
    Ok(result)
}

fn read_model(model: &Bound<'_, PyAny>) -> PyResult<demo::TextModel> {
    let model = model.cast::<PyDict>()?;
    let title = model.get_item("title")?;
    let paragraphs = model.get_item("paragraphs")?;
    let (Some(title), Some(paragraphs)) = (title, paragraphs) else {
        return Err(PyValueError::new_err(
            "Expected an object with title and paragraphs.",
        ));
    };
    if model.len() != 2 {
        return Err(PyValueError::new_err(
            "Expected an object with title and paragraphs.",
        ));
    }
    let paragraphs = paragraphs.cast::<PyList>()?;
    if paragraphs.len() > demo::MAX_PARAGRAPHS {
        return Err(PyValueError::new_err(
            "At most 2000 paragraphs are supported.",
        ));
    }
    let mut remaining = demo::MAX_JSON;
    let mut read_text = |value: &Bound<'_, PyAny>| -> PyResult<String> {
        let text = value.cast::<PyString>()?;
        if text.len()? > remaining {
            return Err(PyValueError::new_err(
                "DOCX text exceeds the editor size limit.",
            ));
        }
        let text = text.to_str().map_err(|_| {
            PyValueError::new_err("Title and paragraphs must contain only valid DOCX text.")
        })?;
        remaining = remaining
            .checked_sub(text.len())
            .ok_or_else(|| PyValueError::new_err("DOCX text exceeds the editor size limit."))?;
        Ok(text.to_owned())
    };
    let title = read_text(&title)?;
    let paragraphs = paragraphs
        .iter()
        .map(|value| read_text(&value))
        .collect::<PyResult<_>>()?;
    Ok(demo::TextModel { title, paragraphs })
}

#[pyfunction]
fn editor_demo_sample(py: Python<'_>) -> PyResult<Bound<'_, PyDict>> {
    model_object(py, demo::sample())
}

#[pyfunction]
fn editor_demo_open_docx<'py>(
    py: Python<'py>,
    data: &Bound<'py, PyBytes>,
) -> PyResult<Bound<'py, PyDict>> {
    let bytes = data.as_bytes();
    let model = py.detach(|| demo::open_docx(bytes)).map_err(rust_error)?;
    model_object(py, model)
}

#[pyfunction]
fn editor_demo_export_docx<'py>(
    py: Python<'py>,
    model: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyBytes>> {
    let model = read_model(model)?;
    let bytes = py
        .detach(|| demo::export_docx(&model))
        .map_err(rust_error)?;
    Ok(PyBytes::new(py, &bytes))
}

#[pyfunction]
fn editor_demo_preserving_leading_title(
    py: Python<'_>,
    data: &Bound<'_, PyBytes>,
) -> PyResult<bool> {
    let bytes = data.as_bytes();
    py.detach(|| demo::preserving_leading_title(bytes))
        .map_err(rust_error)
}

#[pyfunction]
fn editor_demo_same_package_payloads(
    py: Python<'_>,
    left: &Bound<'_, PyBytes>,
    right: &Bound<'_, PyBytes>,
) -> PyResult<bool> {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    py.detach(|| demo::same_package_payloads(left, right))
        .map_err(rust_error)
}

pub(super) fn register(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(editor_demo_sample, module)?)?;
    module.add_function(wrap_pyfunction!(editor_demo_open_docx, module)?)?;
    module.add_function(wrap_pyfunction!(editor_demo_export_docx, module)?)?;
    module.add_function(wrap_pyfunction!(
        editor_demo_preserving_leading_title,
        module
    )?)?;
    module.add_function(wrap_pyfunction!(editor_demo_same_package_payloads, module)?)?;
    Ok(())
}
