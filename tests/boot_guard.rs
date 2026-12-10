//! The application refuses to boot with debug on in production.

#[test]
#[should_panic(expected = "APP_DEBUG=true is not allowed")]
fn booting_in_production_with_debug_on_panics() {
    // `Application::create` is synchronous and runs the `with_config` hooks before any I/O.
    let _ = app::testing::configure()
        .with_envs([("APP_ENV", "production"), ("APP_DEBUG", "true")])
        .create();
}
