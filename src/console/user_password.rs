use laravel::console::{Console, command};
use laravel::db;
use laravel::hash;

use super::user_create::{Asked, ask_password, info};
use crate::actions::password_broker::set_password;
use crate::models::User;

/// Set a new password for a user and sign them out everywhere.
#[command("user:password")]
pub async fn change_password(
    console: &mut Console,
    /// The account's email
    email: String,
) -> laravel::Result<u8> {
    let Some(user) = User::first_where(User::email.eq(email.trim().to_lowercase())).await? else {
        console.error("No hay ninguna cuenta con ese email.");

        return Ok(1);
    };
    let password = match ask_password(console, "Nueva contraseña").await? {
        Asked::Value(password) => password,
        Asked::Abort => return Ok(1),
        Asked::NoTerminal => {
            console.error("user:password is interactive by design; run it from a terminal.");

            return Ok(1);
        }
    };
    let question = format!(
        "¿Cambiar la contraseña de {} y cerrar todas sus sesiones y tokens?",
        user.name
    );
    if !console.confirm(question).default(false).await? {
        console.warn("No se ha cambiado nada.");

        return Ok(1);
    }

    let hash = hash::make(&password).await?;
    db::transaction(async |_| set_password(&user, &hash).await).await?;

    info(
        console,
        &format!(
            "Contraseña cambiada. {} tendrá que volver a entrar y generar tokens nuevos para sus asistentes.",
            user.name
        ),
    );

    Ok(0)
}
