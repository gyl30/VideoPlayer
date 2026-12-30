use super::{Picture, Session};
use std::{path::PathBuf, sync::Arc};
pub(crate) struct Capture {
    pub media: PathBuf,
    pub sideways: bool,
    picture: Arc<Picture>,
}
impl Session {
    pub fn capture(&self) -> Option<Capture> {
        Some(Capture {
            media: self.path.clone(),
            sideways: self.details.sideways,
            picture: self.original.clone()?,
        })
    }
}
impl Capture {
    pub fn picture(self) -> anyhow::Result<Arc<Picture>> {
        Ok(self.picture)
    }
}
