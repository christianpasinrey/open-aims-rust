//! `user:create` and the HTTP forms share ONE password rule: the app's default `PasswordRule`,
//! whose production strictness comes from `password_defaults` in `src/app.rs`.

use app::models::User;
use laravel::testing::prelude::*;
use laravel::validation::PasswordRule;

/// The test harness refuses `APP_ENV=production`, so the production rule is installed the way
/// `src/app.rs` installs the default. Once `password_defaults` (task 1) is on this branch, call
/// `app::password_defaults(true)` here so the test pins the real rule.
fn production() -> Application {
    app::testing::configure()
        .with_services(|app| {
            app.instance(PasswordRule::min(12).mixed_case().letters().numbers().symbols());
        })
        .create()
}

#[laravel::test(app = production)]
async fn the_command_follows_the_applications_default_password_rule(app: Application) -> laravel::Result<()> {
    // Eight characters pass the plain default (min 8); only the strict rule refuses them.
    app.command("user:create")
        .expects_question("Nombre", "Ines Vega")
        .expects_question("Email", "ines@example.com")
        .expects_password("Contraseña", "Ab-1xyz!")
        .await
        .assert_failed()
        .assert_error_output_contains("The password field must be at least 12 characters.");

    assert_eq!(User::query().count().await?, 0);

    app.command("user:create")
        .expects_question("Nombre", "Ines Vega")
        .expects_question("Email", "ines@example.com")
        .expects_password("Contraseña", "Strong-Pass-123!")
        .expects_password("Confirma la contraseña", "Strong-Pass-123!")
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_successful();

    assert_eq!(User::query().count().await?, 1);

    Ok(())
}
