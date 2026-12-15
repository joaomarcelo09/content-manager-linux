use cm_domain::{Integration, Steam};

pub struct Unconfigured;

impl Steam for Unconfigured {
    fn integration(&self) -> Integration {
        Integration::NotConfigured
    }
}
