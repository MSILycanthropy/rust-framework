#![cfg(not(feature = "minimal"))]

pub async fn index(page: Query<Filters>) -> Json<Vec<Post>> {
    todo!()
}

#[cfg(feature = "drafts")]
pub async fn drafts() {}

pub async fn generic<T>(value: Json<T>) {}

pub async fn opaque(value: impl Sized) {}

pub fn synchronous() {}

async fn private() {}

pub async fn r#match() {}

pub(crate) async fn internal() {}

pub(in crate::http) async fn narrower() {}
