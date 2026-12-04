pub mod posts;
#[path = "elsewhere/legacy.rs"]
pub mod legacy;
pub mod r#type;

pub(crate) mod inline {
    pub async fn nested() {}

    pub(super) async fn for_the_parent() {}
}

mod hidden {
    pub async fn unreachable() {}
}
