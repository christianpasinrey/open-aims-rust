//! `user:create`, ported from `tests/Feature/Console/CreateUserCommandTest.php`.

use app::core::workspace::{OperatorRole, memberships_of};
use app::models::User;
use app::modules::workspaces::models::Workspace;
use laravel::db;
use laravel::hash;
use laravel::model::create;
use laravel::testing::prelude::*;

const PASSWORD: &str = "correct-horse-battery";
const NO_WORKSPACES: &str = "No hay workspaces todavía: el usuario se creará sin pertenencia.";

async fn user_count() -> laravel::Result<u64> {
    User::query().count().await
}

async fn email_exists(email: &str) -> laravel::Result<bool> {
    Ok(User::query().filter(User::email.eq(email)).first().await?.is_some())
}

#[laravel::test]
async fn it_creates_a_verified_user_with_a_working_bcrypt_password(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Ana Ruiz")
        .expects_question("Email", "ana@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_successful()
        .assert_output_contains("INFO  Usuario ana@example.com creado (#");

    let user = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .expect("the user was created");
    assert_eq!(user.name, "Ana Ruiz");
    assert!(user.email_verified_at.is_some(), "the user is created already verified");

    let stored: String = db::query!("SELECT password FROM users WHERE id = {user.id}")
        .scalar()
        .await?
        .unwrap();
    assert!(stored.starts_with("$2y$"), "bcrypt, in PHP's prefix: {stored}");
    assert!(hash::check(PASSWORD, &user.password).await);

    app.post("/login")
        .from("/login")
        .form([("email", "ana@example.com"), ("password", PASSWORD)])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn it_asks_for_the_password_with_hidden_input_and_never_prints_it(app: Application) -> laravel::Result<()> {
    // `expects_password` only matches a hidden prompt: asking with a visible one would panic.
    let result = app
        .command("user:create")
        .expects_question("Nombre", "Bruno Diaz")
        .expects_question("Email", "bruno@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation("¿Crear el usuario?", true)
        .await;

    result.assert_successful();
    result
        .assert_output_missing(PASSWORD)
        .assert_error_output_missing(PASSWORD);

    Ok(())
}

#[laravel::test]
async fn the_command_defines_no_password_option(app: Application) -> laravel::Result<()> {
    app.command("user:create --password=correct-horse-battery")
        .await
        .assert_exit_code(2);

    assert_eq!(user_count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn it_skips_the_workspace_step_when_no_workspace_exists(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Carla Gil")
        .expects_question("Email", "carla@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_successful()
        .assert_output_contains(NO_WORKSPACES)
        .assert_output_contains("Workspace")
        .assert_output_contains("ninguno");

    assert!(email_exists("carla@example.com").await?);

    Ok(())
}

#[laravel::test]
async fn it_creates_a_user_attached_to_the_chosen_workspace(app: Application) -> laravel::Result<()> {
    let workspace = create!(Workspace::factory() { name: "Acme" }).await?;
    create!(Workspace::factory() { name: "Beta" }).await?;

    app.command("user:create")
        .expects_question("Nombre", "Ana Ruiz")
        .expects_question("Email", "ana@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_choice("Workspace", Some(workspace.id))
        .expects_choice("Rol", OperatorRole::Admin)
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_successful()
        .assert_output_contains("Acme (admin)");

    let user = User::query()
        .filter(User::email.eq("ana@example.com"))
        .first()
        .await?
        .expect("the user was created");
    let roles = memberships_of(user.id)
        .await?
        .into_iter()
        .map(|membership| (membership.workspace_id, membership.role))
        .collect::<Vec<_>>();
    assert_eq!(roles, [(workspace.id, "admin".to_owned())]);

    Ok(())
}

#[laravel::test]
async fn choosing_no_workspace_creates_a_user_without_membership(app: Application) -> laravel::Result<()> {
    Workspace::factory().create().await?;

    app.command("user:create")
        .expects_question("Nombre", "Bruno Diaz")
        .expects_question("Email", "bruno@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_choice("Workspace", None::<u64>)
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_successful()
        .assert_output_contains("ninguno");

    let user = User::query()
        .filter(User::email.eq("bruno@example.com"))
        .first()
        .await?
        .expect("the user was created");
    assert!(memberships_of(user.id).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn declining_after_choosing_a_workspace_creates_nothing(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;

    app.command("user:create")
        .expects_question("Nombre", "Fran Mora")
        .expects_question("Email", "fran@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_choice("Workspace", Some(workspace.id))
        .expects_choice("Rol", OperatorRole::Member)
        .expects_confirmation("¿Crear el usuario?", false)
        .await
        .assert_failed();

    assert!(!email_exists("fran@example.com").await?);
    app.assert_database_missing(
        "workspace_members",
        json!({ "workspace_id": workspace.id, "role": "member" }),
    )
    .await;

    Ok(())
}

#[laravel::test]
async fn it_refuses_to_run_without_interaction(app: Application) -> laravel::Result<()> {
    app.command("user:create --no-interaction")
        .await
        .assert_failed()
        .assert_error_output_contains("user:create is interactive by design; run it from a terminal.");

    assert_eq!(user_count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn it_rejects_a_duplicate_email(app: Application) -> laravel::Result<()> {
    create!(User::factory() { email: "taken@example.com" }).await?;
    let before = user_count().await?;

    app.command("user:create")
        .expects_question("Nombre", "Dora Paz")
        .expects_question("Email", "taken@example.com")
        .await
        .assert_failed()
        .assert_error_output_contains("The email has already been taken.");

    assert_eq!(user_count().await?, before);

    Ok(())
}

#[laravel::test]
async fn it_rejects_an_email_that_is_not_an_email(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Gael Rey")
        .expects_question("Email", "not-an-email")
        .await
        .assert_failed()
        .assert_error_output_contains("The email field must be a valid email address.");

    Ok(())
}

#[laravel::test]
async fn it_rejects_a_missing_or_overlong_name(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "")
        .await
        .assert_failed()
        .assert_error_output_contains("The name field is required.");

    app.command("user:create")
        .expects_question("Nombre", "x".repeat(256))
        .await
        .assert_failed()
        .assert_error_output_contains("The name field must not be greater than 255 characters.");

    assert_eq!(user_count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn it_rejects_a_password_that_fails_the_application_rules(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Eva Sol")
        .expects_question("Email", "eva@example.com")
        .expects_password("Contraseña", "short")
        .await
        .assert_failed()
        .assert_error_output_contains("The password field must be at least 8 characters.")
        .assert_error_output_missing("short\n");

    assert!(!email_exists("eva@example.com").await?);

    Ok(())
}

#[laravel::test]
async fn it_rejects_a_confirmation_that_does_not_match(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Hugo Sanz")
        .expects_question("Email", "hugo@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", "something-else-entirely")
        .await
        .assert_failed()
        .assert_error_output_contains("La confirmación no coincide.");

    assert!(!email_exists("hugo@example.com").await?);

    Ok(())
}

#[laravel::test]
async fn it_creates_nothing_when_the_confirmation_is_declined(app: Application) -> laravel::Result<()> {
    app.command("user:create")
        .expects_question("Nombre", "Fran Mora")
        .expects_question("Email", "fran@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_confirmation("¿Crear el usuario?", false)
        .await
        .assert_failed()
        .assert_error_output_contains("Cancelado, no se ha creado nada.");

    assert!(!email_exists("fran@example.com").await?);

    Ok(())
}

/// Removes every workspace as soon as a user is inserted (inside the command's transaction), so the
/// membership step finds no workspace and fails.
fn app_losing_its_workspaces() -> Application {
    app::testing::configure()
        .with_events(|events, _| {
            events.listen_at_dispatch(remove_workspaces);
        })
        .create()
}

async fn remove_workspaces(_: laravel::event::Event<laravel::model::Created<User>>) -> laravel::Result<()> {
    db::query!("DELETE FROM workspaces").statement().await?;
    Ok(())
}

#[laravel::test(app = app_losing_its_workspaces)]
async fn a_failed_membership_rolls_the_user_back(app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;

    app.command("user:create")
        .expects_question("Nombre", "Gina Paz")
        .expects_question("Email", "gina@example.com")
        .expects_password("Contraseña", PASSWORD)
        .expects_password("Confirma la contraseña", PASSWORD)
        .expects_choice("Workspace", Some(workspace.id))
        .expects_choice("Rol", OperatorRole::Member)
        .expects_confirmation("¿Crear el usuario?", true)
        .await
        .assert_failed();

    assert!(!email_exists("gina@example.com").await?);
    app.assert_database_has("workspaces", json!({ "id": workspace.id }))
        .await;

    Ok(())
}
