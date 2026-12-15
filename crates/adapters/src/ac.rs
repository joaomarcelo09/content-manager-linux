use cm_domain::{AssettoCorsa, Integration};

pub struct Unconfigured;

impl AssettoCorsa for Unconfigured {
    fn integration(&self) -> Integration {
        Integration::NotConfigured
    }
}
