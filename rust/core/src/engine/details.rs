#[derive(Default, Debug)]
pub(crate) struct Details {
    pub container: String,
    pub bytes: u64,
    pub color: String,
    pub stats: Statistics,
    pub video: String,
    pub dimensions: Option<(i32, i32)>,
    pub sideways: bool,
    pub decoder: String,
    pub audio: String,
    pub rate: Option<i32>,
    pub channels: Option<i32>,
    pub hdr: Option<&'static str>,
    pub fps: Option<f64>,
}

#[derive(Default, Debug)]
pub(crate) struct Statistics {
    pub dropped: u64,
    pub presented: u64,
    pub video: Option<(u32, u32)>,
    pub audio: Option<(u32, u32)>,
}
