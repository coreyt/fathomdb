use super::*;

// Shared native carriers and conversions.

fn prop_err(as_filter: bool, msg: impl Into<String>) -> PyErr {
    if as_filter {
        InvalidFilterError::new_err(msg.into())
    } else {
        WriteValidationError::new_err(msg.into())
    }
}

pub(super) fn py_property_value_to_rust(
    value: &Bound<'_, PyAny>,
    as_filter: bool,
) -> PyResult<RustPropertyValue> {
    // Check `PyBool` BEFORE `PyInt` because Python `bool` subclasses `int`.
    if value.is_instance_of::<PyBool>() {
        return Ok(RustPropertyValue::Bool(value.extract::<bool>()?));
    }
    if value.is_instance_of::<PyInt>() {
        return value
            .extract::<i64>()
            .map(RustPropertyValue::Int)
            .map_err(|_| prop_err(as_filter, "integer property value out of signed 64-bit range"));
    }
    if value.is_instance_of::<pyo3::types::PyFloat>() {
        let f = value.extract::<f64>()?;
        if !f.is_finite() {
            return Err(prop_err(as_filter, "float property value must be finite"));
        }
        let f = if f == 0.0 { 0.0 } else { f };
        return Ok(RustPropertyValue::Float(f));
    }
    if value.is_instance_of::<pyo3::types::PyString>() {
        let s = extract_validated_str(value)?;
        if s.contains('\x1e') {
            return Err(prop_err(
                as_filter,
                "property string value must not contain record separator bytes",
            ));
        }
        return Ok(RustPropertyValue::String(s));
    }
    Err(prop_err(as_filter, "property value must be str, int, float, or bool"))
}

pub(super) fn py_property_map_to_rust(
    value: Option<Bound<'_, PyAny>>,
) -> PyResult<Option<RustPropertyMap>> {
    let Some(val) = value else {
        return Ok(None);
    };
    if val.is_none() {
        return Ok(None);
    }
    let dict = val
        .cast::<PyDict>()
        .map_err(|_| WriteValidationError::new_err("properties must be a dict or None"))?;
    let mut map = RustPropertyMap::new();
    for (k, v) in dict.iter() {
        if !k.is_instance_of::<pyo3::types::PyString>() {
            return Err(WriteValidationError::new_err("property key must be a str"));
        }
        let key = extract_validated_str(&k)?;
        if key.is_empty() {
            return Err(WriteValidationError::new_err("property key must not be empty"));
        }
        if key.contains('\x1e') {
            return Err(WriteValidationError::new_err(
                "property key must not contain record separator bytes",
            ));
        }
        let prop_val = py_property_value_to_rust(&v, false)?;
        map.insert(key, prop_val);
    }
    if map.is_empty() {
        Ok(None)
    } else {
        Ok(Some(map))
    }
}

pub(super) fn rust_property_map_to_py<'py>(
    py: Python<'py>,
    props: Option<&RustPropertyMap>,
) -> PyResult<Option<Bound<'py, PyDict>>> {
    let Some(map) = props else {
        return Ok(None);
    };
    if map.is_empty() {
        return Ok(None);
    }
    let dict = PyDict::new(py);
    for (k, v) in map {
        match v {
            RustPropertyValue::String(s) => dict.set_item(k, s)?,
            RustPropertyValue::Int(i) => dict.set_item(k, *i)?,
            RustPropertyValue::Float(f) => {
                let norm = if *f == 0.0 { 0.0 } else { *f };
                dict.set_item(k, norm)?;
            }
            RustPropertyValue::Bool(b) => dict.set_item(k, *b)?,
        }
    }
    Ok(Some(dict))
}

pub(super) fn py_property_predicate_to_rust(
    item: &Bound<'_, PyAny>,
) -> PyResult<RustPropertyPredicate> {
    let (key_obj, op_obj, val_obj) = if let Ok(dict) = item.cast::<PyDict>() {
        let key = dict
            .get_item("key")?
            .ok_or_else(|| InvalidFilterError::new_err("property predicate missing 'key'"))?;
        let op = dict
            .get_item("op")?
            .ok_or_else(|| InvalidFilterError::new_err("property predicate missing 'op'"))?;
        let val = dict
            .get_item("value")?
            .ok_or_else(|| InvalidFilterError::new_err("property predicate missing 'value'"))?;
        (key, op, val)
    } else if let Ok((k, o, v)) =
        item.extract::<(Bound<'_, PyAny>, Bound<'_, PyAny>, Bound<'_, PyAny>)>()
    {
        (k, o, v)
    } else {
        let key = item
            .getattr("key")
            .map_err(|_| InvalidFilterError::new_err("property predicate missing 'key'"))?;
        let op = item
            .getattr("op")
            .map_err(|_| InvalidFilterError::new_err("property predicate missing 'op'"))?;
        let val = item
            .getattr("value")
            .map_err(|_| InvalidFilterError::new_err("property predicate missing 'value'"))?;
        (key, op, val)
    };
    if !key_obj.is_instance_of::<pyo3::types::PyString>() {
        return Err(InvalidFilterError::new_err("property predicate key must be a str"));
    }
    let key = extract_validated_str(&key_obj)?;
    if key.is_empty() || key.contains('\x1e') {
        return Err(InvalidFilterError::new_err(
            "property predicate key must be non-empty and contain no record separator bytes",
        ));
    }
    if !op_obj.is_instance_of::<pyo3::types::PyString>() {
        return Err(InvalidFilterError::new_err("property predicate op must be a str"));
    }
    let op_str = extract_validated_str(&op_obj)?;
    let op = RustPropertyComparisonOp::parse(&op_str).ok_or_else(|| {
        InvalidFilterError::new_err(format!(
            "unknown property predicate op {op_str:?}; expected eq/ne/lt/lte/gt/gte"
        ))
    })?;
    let value = py_property_value_to_rust(&val_obj, true)?;
    if matches!(value, RustPropertyValue::Bool(_))
        && matches!(
            op,
            RustPropertyComparisonOp::Lt
                | RustPropertyComparisonOp::Lte
                | RustPropertyComparisonOp::Gt
                | RustPropertyComparisonOp::Gte
        )
    {
        return Err(InvalidFilterError::new_err(
            "ordering operators are invalid for boolean properties",
        ));
    }
    Ok(RustPropertyPredicate { key, op, value })
}

pub(super) fn py_property_predicates_to_rust(
    preds: Option<&Bound<'_, PyList>>,
) -> PyResult<Vec<RustPropertyPredicate>> {
    let Some(list) = preds else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(list.len());
    for item in list.iter() {
        out.push(py_property_predicate_to_rust(&item)?);
    }
    Ok(out)
}

pub(super) fn py_graph_arm_options_to_rust(
    graph_seed: &str,
    graph_seed_k: i64,
    graph_edge_kinds: Option<Vec<String>>,
    graph_edge_predicates: Option<&Bound<'_, PyList>>,
) -> PyResult<RustGraphArmOptions> {
    validate_ffi_string_py(graph_seed)?;
    let seed = RustGraphSeedMode::from_str_opt(graph_seed).ok_or_else(|| {
        InvalidArgumentError::new_err(format!(
            "graph_seed must be 'graph_fts', 'fused_top_k', or 'both'; got {graph_seed:?}"
        ))
    })?;
    let seed_k = usize::try_from(graph_seed_k).map_err(|_| {
        InvalidArgumentError::new_err(format!(
            "graph_seed_k must be an integer in 1..=100; got {graph_seed_k}"
        ))
    })?;
    let edge_kinds = graph_edge_kinds.unwrap_or_default();
    for kind in &edge_kinds {
        validate_ffi_string_py(kind)?;
    }
    let edge_predicates = py_property_predicates_to_rust(graph_edge_predicates)?;
    let mut options = RustGraphArmOptions::default();
    options.graph_seed = seed;
    options.graph_seed_k = seed_k;
    options.graph_edge_kinds = edge_kinds;
    options.graph_edge_predicates = edge_predicates;
    options.validate().map_err(engine_error_to_py)?;
    Ok(options)
}

#[pyclass(module = "fathomdb._fathomdb", name = "NodeRecord", frozen, skip_from_py_object)]
#[derive(Clone)]
pub(super) struct PyNodeRecord {
    #[pyo3(get)]
    logical_id: String,
    #[pyo3(get)]
    kind: String,
    #[pyo3(get)]
    body: String,
    #[pyo3(get)]
    write_cursor: u64,
    properties: Option<RustPropertyMap>,
}

#[pymethods]
impl PyNodeRecord {
    #[getter]
    fn properties<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        rust_property_map_to_py(py, self.properties.as_ref())
    }
}

impl PyNodeRecord {
    pub(super) fn from_rust(r: &RustNodeRecord) -> Self {
        Self {
            logical_id: r.logical_id.clone(),
            kind: r.kind.clone(),
            body: r.body.clone(),
            write_cursor: r.write_cursor,
            properties: r.properties.clone(),
        }
    }
}

/// 0.8.20 Slice 10b (R-20-RV / R-20-NV) — the Python face of `ReadView`.
///
/// Idiomatic `snake_case` keyword arguments; every one defaults to the STRICT
/// view, so `ReadView()` (and passing no `view=` at all) reproduces the shipped
/// read behaviour exactly.
///
/// World-time only — there is deliberately no `history_as_of`.
#[pyclass(module = "fathomdb._fathomdb", name = "ReadView", frozen, get_all, skip_from_py_object)]
#[derive(Clone, Default)]
pub(super) struct PyReadView {
    /// Relax `superseded_at IS NULL` — include historical versions.
    include_superseded: bool,
    /// Relax `state = 'active'` — include non-active lifecycle states.
    include_inactive: bool,
    /// Relax the validity window entirely (ignores `valid_as_of`).
    include_out_of_window: bool,
    /// Validity instant, INTEGER epoch SECONDS. `None` = now.
    valid_as_of: Option<i64>,
}

#[pymethods]
impl PyReadView {
    #[new]
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (
        include_superseded = false,
        include_inactive = false,
        include_out_of_window = false,
        valid_as_of = None,
    ))]
    fn new(
        include_superseded: bool,
        include_inactive: bool,
        include_out_of_window: bool,
        valid_as_of: Option<i64>,
    ) -> Self {
        Self { include_superseded, include_inactive, include_out_of_window, valid_as_of }
    }
}

impl PyReadView {
    pub(super) fn to_rust(&self) -> RustReadView {
        RustReadView {
            include_superseded: self.include_superseded,
            include_inactive: self.include_inactive,
            include_out_of_window: self.include_out_of_window,
            valid_as_of: self.valid_as_of,
        }
    }
}

/// `view=None` means the strict default view.
pub(super) fn read_view_or_default(view: Option<&PyReadView>) -> RustReadView {
    view.map(PyReadView::to_rust).unwrap_or_default()
}

/// Versioned eligibility and validity context for frozen search.
#[pyclass(module = "fathomdb._fathomdb", name = "ReadContextV1", frozen, skip_from_py_object)]
#[derive(Clone)]
pub(super) struct PyReadContextV1 {
    pub(super) inner: RustReadContextV1,
}

#[pymethods]
impl PyReadContextV1 {
    #[new]
    #[pyo3(signature = (
        view=None, source_type=None, kind=None, created_after=None, status=None,
        attributes=None, schema_version=1, property_predicates=None
    ))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        view: Option<&PyReadView>,
        source_type: Option<String>,
        kind: Option<String>,
        created_after: Option<i64>,
        status: Option<String>,
        attributes: Option<Vec<(String, String)>>,
        schema_version: u32,
        property_predicates: Option<&Bound<'_, PyList>>,
    ) -> PyResult<Self> {
        let mut eligibility = RustSearchFilter::default();
        eligibility.source_type = source_type;
        eligibility.kind = kind;
        eligibility.created_after = created_after;
        eligibility.status = status;
        eligibility.attributes = attributes.unwrap_or_default();
        eligibility.property_predicates = py_property_predicates_to_rust(property_predicates)?;
        if schema_version != 1 {
            return Err(frozen_read_error_to_py(&fathomdb_engine::FrozenReadError {
                reason: fathomdb_engine::FrozenReadErrorReason::UnsupportedSchemaVersion,
                field_path: "/schemaVersion".into(),
            }));
        }
        let inner = RustReadContextV1::new(read_view_or_default(view), eligibility)
            .map_err(engine_error_to_py)?;
        Ok(Self { inner })
    }

    #[getter]
    fn schema_version(&self) -> u32 {
        self.inner.schema_version
    }
}

/// Engine-minted authenticated read context.
#[pyclass(module = "fathomdb._fathomdb", name = "FrozenReadContextV1", frozen, skip_from_py_object)]
#[derive(Clone)]
pub(super) struct PyFrozenReadContextV1 {
    pub(super) inner: RustFrozenReadContextV1,
}

#[pymethods]
impl PyFrozenReadContextV1 {
    #[new]
    #[pyo3(signature = (effective_valid_at, context, token, schema_version=1))]
    fn new(
        effective_valid_at: i64,
        context: &PyReadContextV1,
        token: String,
        schema_version: u32,
    ) -> Self {
        Self {
            inner: RustFrozenReadContextV1 {
                schema_version,
                effective_valid_at,
                context: context.inner.clone(),
                token,
            },
        }
    }

    #[getter]
    fn schema_version(&self) -> u32 {
        self.inner.schema_version
    }

    #[getter]
    fn effective_valid_at(&self) -> i64 {
        self.inner.effective_valid_at
    }

    #[getter]
    fn token(&self) -> &str {
        &self.inner.token
    }

    #[getter]
    fn context(&self) -> PyReadContextV1 {
        PyReadContextV1 { inner: self.inner.context.clone() }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "CounterSnapshot",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyCounterSnapshot {
    pub(super) queries: u64,
    pub(super) writes: u64,
    pub(super) write_rows: u64,
    pub(super) admin_ops: u64,
    pub(super) cache_hit: u64,
    pub(super) cache_miss: u64,
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "MigrationStepReport",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyMigrationStepReport {
    step_id: u32,
    duration_ms: Option<u64>,
    failed: bool,
}

impl PyMigrationStepReport {
    pub(super) fn from_rust(r: &RustMigrationStepReport) -> Self {
        Self { step_id: r.step_id, duration_ms: r.duration_ms, failed: r.failed }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "EmbedderIdentity",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyEmbedderIdentity {
    name: String,
    revision: String,
    dimension: u32,
}

impl PyEmbedderIdentity {
    pub(super) fn from_rust(id: &RustEmbedderIdentity) -> Self {
        Self { name: id.name.clone(), revision: id.revision.clone(), dimension: id.dimension }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "CudaAllocatorReport",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyCudaAllocatorReport {
    pub(super) path: Option<String>,
    pub(super) reason: String,
    pub(super) pool_max_size_bytes: Option<u64>,
    pub(super) release_threshold: Option<String>,
    pub(super) module_load_init: String,
    pub(super) pool_mode: Option<String>,
    pub(super) pool_mode_source: Option<String>,
    pub(super) pool_max_size_source: Option<String>,
    pub(super) pool_release_threshold_source: Option<String>,
}

impl PyCudaAllocatorReport {
    pub(super) fn from_rust(report: &RustCudaAllocatorReport) -> Self {
        Self {
            path: report.path.map(|path| path.as_str().to_string()),
            reason: report.reason.as_str().to_string(),
            pool_max_size_bytes: report.pool_max_size_bytes,
            release_threshold: report.release_threshold.map(|t| t.as_str().to_string()),
            module_load_init: report.module_load_init.as_str().to_string(),
            pool_mode: report.pool_mode.map(|mode| mode.as_str().to_string()),
            pool_mode_source: report.pool_mode_source.map(|source| source.as_str().to_string()),
            pool_max_size_source: report
                .pool_max_size_source
                .map(|source| source.as_str().to_string()),
            pool_release_threshold_source: report
                .pool_release_threshold_source
                .map(|source| source.as_str().to_string()),
        }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "CudaLibraryReport",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyCudaLibraryReport {
    pub(super) library: String,
    pub(super) opened_as: String,
    pub(super) path: Option<String>,
    pub(super) version: Option<String>,
    pub(super) built_major: u32,
}

impl PyCudaLibraryReport {
    pub(super) fn from_rust(report: &RustCudaLibraryReport) -> Self {
        Self {
            library: report.library.clone(),
            opened_as: report.opened_as.clone(),
            path: report.path.clone(),
            version: report.version.clone(),
            built_major: report.built_major,
        }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "CudaDeviceInfo",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyCudaDeviceInfo {
    pub(super) ordinal: usize,
    pub(super) uuid: Option<String>,
    pub(super) name: Option<String>,
    pub(super) driver_version: Option<String>,
    pub(super) compute_capability: Option<String>,
    pub(super) cuda_toolkit_version: Option<String>,
    pub(super) cuda_allocator: Option<PyCudaAllocatorReport>,
    pub(super) cuda_libraries: Vec<PyCudaLibraryReport>,
}

impl PyCudaDeviceInfo {
    pub(super) fn from_rust(info: &RustCudaDeviceInfo) -> Self {
        Self {
            ordinal: info.ordinal,
            uuid: info.uuid.clone(),
            name: info.name.clone(),
            driver_version: info.driver_version.clone(),
            compute_capability: info.compute_capability.clone(),
            cuda_toolkit_version: info.cuda_toolkit_version.clone(),
            cuda_allocator: info.cuda_allocator.as_ref().map(PyCudaAllocatorReport::from_rust),
            cuda_libraries: info
                .cuda_libraries
                .iter()
                .map(PyCudaLibraryReport::from_rust)
                .collect(),
        }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "CudaVisibleDevice",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyCudaVisibleDevice {
    pub(super) visible_ordinal: usize,
    pub(super) uuid: String,
    pub(super) name: String,
    pub(super) compute_capability: Option<String>,
}

impl PyCudaVisibleDevice {
    pub(super) fn from_rust(device: &RustCudaVisibleDevice) -> Self {
        Self {
            visible_ordinal: device.visible_ordinal,
            uuid: device.uuid.clone(),
            name: device.name.clone(),
            compute_capability: device.compute_capability.clone(),
        }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "EffectiveEmbedDevice",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyEffectiveEmbedDevice {
    pub(super) kind: String,
    pub(super) cuda_device: Option<PyCudaDeviceInfo>,
}

impl PyEffectiveEmbedDevice {
    pub(super) fn from_rust(device: &RustEffectiveEmbedDevice) -> Self {
        match device {
            RustEffectiveEmbedDevice::Cpu => Self { kind: "cpu".to_string(), cuda_device: None },
            RustEffectiveEmbedDevice::Cuda(info) => Self {
                kind: "cuda".to_string(),
                cuda_device: Some(PyCudaDeviceInfo::from_rust(info)),
            },
        }
    }
}

#[pyclass(
    module = "fathomdb._fathomdb",
    name = "DeviceResolution",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyDeviceResolution {
    pub(super) requested_policy: String,
    pub(super) cuda_compiled: bool,
    pub(super) effective_device: PyEffectiveEmbedDevice,
    pub(super) visible_cuda_devices: Vec<PyCudaVisibleDevice>,
    pub(super) selected_cuda_uuid: Option<String>,
    pub(super) reason: Option<String>,
}

impl PyDeviceResolution {
    pub(super) fn from_rust(resolution: &RustDeviceResolution) -> Self {
        let requested_policy = match resolution.requested_policy {
            RustEmbedDevicePolicy::Auto => "auto".to_string(),
            RustEmbedDevicePolicy::Cpu => "cpu".to_string(),
            RustEmbedDevicePolicy::Cuda(ordinal) => format!("cuda:{ordinal}"),
        };
        Self {
            requested_policy,
            cuda_compiled: resolution.cuda_compiled,
            effective_device: PyEffectiveEmbedDevice::from_rust(&resolution.effective_device),
            visible_cuda_devices: resolution
                .visible_cuda_devices
                .iter()
                .map(PyCudaVisibleDevice::from_rust)
                .collect(),
            selected_cuda_uuid: resolution.selected_cuda_uuid.clone(),
            reason: resolution.reason.map(|reason| reason.as_str().to_string()),
        }
    }

    fn from_reranker(resolution: &RustRerankerDeviceResolution) -> Self {
        let requested_policy = match resolution.requested_policy {
            RustRerankerDevicePolicy::Auto => "auto".to_string(),
            RustRerankerDevicePolicy::Cpu => "cpu".to_string(),
            RustRerankerDevicePolicy::Cuda(ordinal) => format!("cuda:{ordinal}"),
        };
        let effective_device = match &resolution.effective_device {
            RustEffectiveRerankerDevice::Cpu => {
                PyEffectiveEmbedDevice { kind: "cpu".to_string(), cuda_device: None }
            }
            RustEffectiveRerankerDevice::Cuda(info) => PyEffectiveEmbedDevice {
                kind: "cuda".to_string(),
                cuda_device: Some(PyCudaDeviceInfo::from_rust(info)),
            },
        };
        Self {
            requested_policy,
            cuda_compiled: resolution.cuda_compiled,
            effective_device,
            visible_cuda_devices: resolution
                .visible_cuda_devices
                .iter()
                .map(PyCudaVisibleDevice::from_rust)
                .collect(),
            selected_cuda_uuid: resolution.selected_cuda_uuid.clone(),
            reason: resolution.reason.map(|reason| reason.as_str().to_string()),
        }
    }
}

/// Discrete-device global counter and raw control.
#[pyclass(
    module = "fathomdb._fathomdb",
    name = "GpuGlobalFreeMeasurement",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyGpuGlobalFreeMeasurement {
    /// Exact global_free discriminant.
    pub(super) kind: String,
    /// Requested raw bytes per control block.
    pub(super) control_allocation_request_bytes: u64,
    /// Number of resident raw blocks.
    pub(super) control_block_count: usize,
    /// Free bytes before the decisive block.
    pub(super) control_free_before_bytes: u64,
    /// Free bytes while that block is live.
    pub(super) control_free_after_bytes: u64,
    /// Signed raw-control before-minus-after delta.
    pub(super) control_delta_bytes: i128,
    /// Canonical selected-device consumer precondition.
    pub(super) sole_gpu_consumer_precondition: String,
}

/// Integrated-device private USED model and control proof.
#[pyclass(
    module = "fathomdb._fathomdb",
    name = "GpuPrivatePoolUsedMeasurement",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyGpuPrivatePoolUsedMeasurement {
    /// Exact private_pool_used discriminant.
    pub(super) kind: String,
    /// Checked uint64 context ID as lossless decimal text.
    pub(super) context_id: String,
    /// Opaque retained private-pool identity.
    pub(super) pool_identity: String,
    /// Current USED before model load.
    pub(super) used_before_bytes: u64,
    /// Current USED after checked model load.
    pub(super) used_after_bytes: u64,
    /// Signed USED after-minus-before model delta.
    pub(super) delta_bytes: i128,
    /// Exact same-pool control request.
    pub(super) control_request_bytes: u64,
    /// Post-forward USED control baseline.
    pub(super) control_before_bytes: u64,
    /// USED while the completed control is live.
    pub(super) control_live_bytes: u64,
    /// USED after checked control release.
    pub(super) control_released_bytes: u64,
    /// Canonical same-pool exclusivity precondition.
    pub(super) pool_exclusivity_precondition: String,
}

#[derive(Clone)]
pub(super) enum PyGpuAllocationMeasurement {
    GlobalFree(PyGpuGlobalFreeMeasurement),
    PrivatePoolUsed(PyGpuPrivatePoolUsedMeasurement),
}

impl<'py> IntoPyObject<'py> for PyGpuAllocationMeasurement {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;

    fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
        Ok(match self {
            Self::GlobalFree(value) => Py::new(py, value)?.into_bound(py).into_any(),
            Self::PrivatePoolUsed(value) => Py::new(py, value)?.into_bound(py).into_any(),
        })
    }
}

/// Current witness with exactly one frozen method-specific Python object.
#[pyclass(
    module = "fathomdb._fathomdb",
    name = "GpuAllocationWitness",
    frozen,
    get_all,
    skip_from_py_object
)]
#[derive(Clone)]
pub(super) struct PyGpuAllocationWitness {
    /// Current v2 schema.
    pub(super) schema: String,
    /// PID of the witness process.
    pub(super) process_id: u32,
    /// Checked actual INTEGRATED attribute.
    pub(super) device_integrated: bool,
    /// Ordinal requested by policy.
    pub(super) device_ordinal_requested: usize,
    /// Ordinal retained by the model device.
    pub(super) device_ordinal_actual: usize,
    /// Driver UUID of the witnessed device.
    pub(super) device_uuid: String,
    /// Driver device name.
    pub(super) device_name: String,
    /// Driver compute capability.
    pub(super) compute_capability: String,
    /// Actual global diagnostic free bytes before load.
    pub(super) free_before_bytes: u64,
    /// Actual global diagnostic free bytes after load.
    pub(super) free_after_bytes: u64,
    /// Actual global total bytes.
    pub(super) total_bytes: u64,
    /// Signed global before-minus-after diagnostic delta.
    pub(super) delta_bytes: i128,
    /// Declared method-specific model floor.
    pub(super) delta_floor_bytes: u64,
    /// Dimension of the actual model forward.
    pub(super) embedded_vector_dim: usize,
    /// Exact tagged measurement; no irrelevant optional fields.
    pub(super) measurement: PyGpuAllocationMeasurement,
}

impl PyGpuAllocationWitness {
    pub(super) fn from_rust(witness: &RustGpuAllocationWitness) -> Self {
        let measurement = match &witness.measurement {
            fathomdb_embedder::GpuAllocationMeasurement::GlobalFree {
                control_allocation_request_bytes,
                control_block_count,
                control_free_before_bytes,
                control_free_after_bytes,
                control_delta_bytes,
                sole_gpu_consumer_precondition,
            } => PyGpuAllocationMeasurement::GlobalFree(PyGpuGlobalFreeMeasurement {
                kind: "global_free".into(),
                control_allocation_request_bytes: *control_allocation_request_bytes,
                control_block_count: *control_block_count,
                control_free_before_bytes: *control_free_before_bytes,
                control_free_after_bytes: *control_free_after_bytes,
                control_delta_bytes: *control_delta_bytes,
                sole_gpu_consumer_precondition: sole_gpu_consumer_precondition.clone(),
            }),
            fathomdb_embedder::GpuAllocationMeasurement::PrivatePoolUsed {
                context_id,
                pool_identity,
                used_before_bytes,
                used_after_bytes,
                delta_bytes,
                control_request_bytes,
                control_before_bytes,
                control_live_bytes,
                control_released_bytes,
                pool_exclusivity_precondition,
            } => PyGpuAllocationMeasurement::PrivatePoolUsed(PyGpuPrivatePoolUsedMeasurement {
                kind: "private_pool_used".into(),
                context_id: context_id.clone(),
                pool_identity: pool_identity.clone(),
                used_before_bytes: *used_before_bytes,
                used_after_bytes: *used_after_bytes,
                delta_bytes: *delta_bytes,
                control_request_bytes: *control_request_bytes,
                control_before_bytes: *control_before_bytes,
                control_live_bytes: *control_live_bytes,
                control_released_bytes: *control_released_bytes,
                pool_exclusivity_precondition: pool_exclusivity_precondition.clone(),
            }),
        };
        Self {
            schema: TEGRA_GPU_ALLOCATION_WITNESS_SCHEMA.to_owned(),
            process_id: witness.process_id,
            device_integrated: witness.device_integrated,
            device_ordinal_requested: witness.device_ordinal_requested,
            device_ordinal_actual: witness.device_ordinal_actual,
            device_uuid: witness.device_uuid.clone(),
            device_name: witness.device_name.clone(),
            compute_capability: witness.compute_capability.clone(),
            free_before_bytes: witness.free_before_bytes,
            free_after_bytes: witness.free_after_bytes,
            total_bytes: witness.total_bytes,
            delta_bytes: witness.delta_bytes,
            delta_floor_bytes: witness.delta_floor_bytes,
            embedded_vector_dim: witness.embedded_vector_dim,
            measurement,
        }
    }
}

#[pyclass(module = "fathomdb._fathomdb", name = "OpenReport", frozen, get_all)]
pub(super) struct PyOpenReport {
    pub(super) schema_version_before: u32,
    pub(super) schema_version_after: u32,
    pub(super) migration_steps: Vec<PyMigrationStepReport>,
    pub(super) embedder_warmup_ms: u64,
    pub(super) query_backend: String,
    pub(super) default_embedder: PyEmbedderIdentity,
    // EU-5a1/5a2/5b — surfaced to Python verbatim (snake_case).
    /// Wall-time milliseconds the EU-3 loader spent fetching default-
    /// embedder weights, or `None` on full cache hit / caller-supplied
    /// embedder. See `dev/design/embedder.md` §7.
    pub(super) embedder_download_ms: Option<u64>,
    /// Structured loader events (downloads, cache hits, mean-vec pin).
    /// Each item is a `dict` keyed by `"kind"` with variant-specific
    /// payload keys. See [`embedder_event_to_py`] for the per-variant
    /// shape.
    pub(super) embedder_events: Vec<Py<PyAny>>,
    /// Static identity capability — true when the configured default
    /// embedder requires mean-centering (e.g. bge-small).
    pub(super) embedder_mean_centering_required: bool,
    /// Dynamic workspace state — true iff
    /// `_fathomdb_embedder_profiles.mean_vec IS NOT NULL`.
    pub(super) embedder_mean_vec_pinned: bool,
    /// Strict CPU/CUDA selection used to construct the embedder, or `None` when
    /// no embedder was configured.
    pub(super) embedder_device_resolution: Option<PyDeviceResolution>,
    pub(super) reranker_device_resolution: Option<PyDeviceResolution>,
    /// 0.8.23 Slice 80.6 (D-80.6-6, AC80-6) — the in-process GPU allocation
    /// witness, or `None` when this open measured none.
    ///
    /// `None` means **no witness was taken**, never "a witness measured
    /// nothing": a zero, negative, or below-floor allocation delta is a typed
    /// failure inside the witness and fails the open, so a zero-valued record
    /// is not reachable here.
    pub(super) embedder_gpu_allocation_witness: Option<PyGpuAllocationWitness>,
    /// SHA-256 (lowercase hex) of the engine's effective query stop words.
    pub(super) stop_words_sha256: String,
    /// True when this binary was compiled with the `default-reranker` feature.
    pub(super) reranker_compiled: bool,
    /// True when this binary was compiled with CUDA support (`embed-cuda` or `rerank-cuda`).
    pub(super) cuda_compiled: bool,
    /// True when local reranking is ready without network download or GPU allocation.
    pub(super) rerank_available: bool,
}

impl PyOpenReport {
    pub(super) fn from_rust(py: Python<'_>, r: &RustOpenReport) -> Self {
        let embedder_events =
            r.embedder_events.iter().map(|ev| embedder_event_to_py(py, ev)).collect();
        Self {
            schema_version_before: r.schema_version_before,
            schema_version_after: r.schema_version_after,
            migration_steps: r
                .migration_steps
                .iter()
                .map(PyMigrationStepReport::from_rust)
                .collect(),
            embedder_warmup_ms: r.embedder_warmup_ms,
            query_backend: r.query_backend.to_string(),
            default_embedder: PyEmbedderIdentity::from_rust(&r.default_embedder),
            embedder_download_ms: r.embedder_download_ms,
            embedder_events,
            embedder_mean_centering_required: r.embedder_mean_centering_required,
            embedder_mean_vec_pinned: r.embedder_mean_vec_pinned,
            embedder_device_resolution: r
                .embedder_device_resolution
                .as_ref()
                .map(PyDeviceResolution::from_rust),
            reranker_device_resolution: r
                .reranker_device_resolution
                .as_ref()
                .map(PyDeviceResolution::from_reranker),
            embedder_gpu_allocation_witness: r
                .embedder_gpu_allocation_witness
                .as_ref()
                .map(PyGpuAllocationWitness::from_rust),
            stop_words_sha256: r.stop_words_sha256.clone(),
            reranker_compiled: r.reranker_compiled,
            cuda_compiled: r.cuda_compiled,
            rerank_available: r.rerank_available,
        }
    }
}

/// Serialise one [`RustEmbedderEvent`] as a Python `dict`. The `kind`
/// key carries the variant name (`"DefaultEmbedderDownload"`,
/// `"DefaultEmbedderCacheHit"`, `"MeanVecPinned"`); the remaining keys
/// carry the variant payload in snake_case. We pick a dict (rather than
/// a per-variant `#[pyclass]`) so callers can pattern-match on the
/// `"kind"` discriminant without importing leaf classes.
pub(super) fn embedder_event_to_py(py: Python<'_>, ev: &RustEmbedderEvent) -> Py<PyAny> {
    let dict = PyDict::new(py);
    match ev {
        RustEmbedderEvent::DefaultEmbedderDownload {
            file,
            url,
            bytes,
            sha256,
            cache_path,
            duration_ms,
        } => {
            let _ = dict.set_item("kind", "DefaultEmbedderDownload");
            let _ = dict.set_item("file", file);
            let _ = dict.set_item("url", url);
            let _ = dict.set_item("bytes", *bytes);
            let _ = dict.set_item("sha256", sha256);
            let _ = dict.set_item("cache_path", cache_path.display().to_string());
            let _ = dict.set_item("duration_ms", *duration_ms);
        }
        RustEmbedderEvent::DefaultEmbedderCacheHit { file, sha256, cache_path } => {
            let _ = dict.set_item("kind", "DefaultEmbedderCacheHit");
            let _ = dict.set_item("file", file);
            let _ = dict.set_item("sha256", sha256);
            let _ = dict.set_item("cache_path", cache_path.display().to_string());
        }
        RustEmbedderEvent::MeanVecPinned { dim, doc_count } => {
            let _ = dict.set_item("kind", "MeanVecPinned");
            let _ = dict.set_item("dim", *dim);
            let _ = dict.set_item("doc_count", *doc_count);
        }
        RustEmbedderEvent::MeanVecRecomputed { dim, doc_count, trigger } => {
            let _ = dict.set_item("kind", "MeanVecRecomputed");
            let _ = dict.set_item("dim", *dim);
            let _ = dict.set_item("doc_count", *doc_count);
            let _ = dict.set_item("trigger", trigger.as_str());
        }
    }
    dict.into()
}

#[pyclass(name = "BackupReport", get_all, skip_from_py_object)]
#[derive(Clone)]
pub(super) struct PyBackupReport {
    pub(super) path: String,
    pub(super) sha256: String,
    pub(super) bytes: u64,
    pub(super) schema_version: u32,
}

impl PyBackupReport {
    pub(super) fn from_rust(r: RustBackupReport) -> Self {
        Self {
            path: r.path.to_string_lossy().into_owned(),
            sha256: r.sha256,
            bytes: r.bytes,
            schema_version: r.schema_version,
        }
    }
}

#[pyclass(name = "CompactReport", get_all, skip_from_py_object)]
#[derive(Clone)]
pub(super) struct PyCompactReport {
    pub(super) auto_vacuum_mode: String,
    pub(super) page_count_before: u64,
    pub(super) page_count_after: u64,
    pub(super) freelist_before: u64,
    pub(super) freelist_after: u64,
    pub(super) pages_reclaimed: u64,
    pub(super) wal_busy: u32,
    pub(super) wal_log: u32,
    pub(super) wal_checkpointed: u32,
}

impl PyCompactReport {
    pub(super) fn from_rust(r: RustCompactReport) -> Self {
        Self {
            auto_vacuum_mode: r.auto_vacuum_mode,
            page_count_before: r.page_count_before,
            page_count_after: r.page_count_after,
            freelist_before: r.freelist_before,
            freelist_after: r.freelist_after,
            pages_reclaimed: r.pages_reclaimed,
            wal_busy: r.wal_busy,
            wal_log: r.wal_log,
            wal_checkpointed: r.wal_checkpointed,
        }
    }
}
