use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn it_backdrop_without_a_fetched_picture_is_not_found() {
    let root = TempDir::new().unwrap();
    let clock = TestClock::new(START);
    let stack = Stack::start(root.path(), &clock).await;

    // The web app then shows its bundled default photo.
    let image = stack.get("/api/v1/public/backdrop/image", None, 31).await;
    assert_eq!(image.status, StatusCode::NOT_FOUND, "{}", image.text());
}
