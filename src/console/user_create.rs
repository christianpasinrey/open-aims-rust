use laravel::console::{Choice, Console, PromptError, command};
use laravel::db;
use laravel::hash::Password;
use laravel::model::create;
use laravel::validation::{Validate, ValidationError};

use crate::core::workspace::{Operator, OperatorRole, add_member_as_operator, list_workspaces_for_operator};
use crate::leaked_password::NotLeaked;
use crate::models::User;

/// Create a user account interactively (registration is disabled by design).
#[command("user:create")]
pub async fn create_user(console: &mut Console) -> laravel::Result<u8> {
    let name = match ask_name(console).await? {
        Asked::Value(name) => name,
        Asked::Abort => return Ok(1),
        Asked::NoTerminal => {
            console.error("user:create is interactive by design; run it from a terminal.");

            return Ok(1);
        }
    };
    let Asked::Value(email) = ask_email(console).await? else {
        return Ok(1);
    };
    let Asked::Value(password) = ask_password(console, "Contraseña").await? else {
        return Ok(1);
    };

    let membership = ask_for_membership(console).await?;

    console.new_line();
    detail(console, "Nombre", &name);
    detail(console, "Email", &email);
    detail(console, "Workspace", &membership.label());

    if !console.confirm("¿Crear el usuario?").default(true).await? {
        console.warn("Cancelado, no se ha creado nada.");

        return Ok(1);
    }

    let operator = Operator::of(console);
    let user = db::transaction(async |_| {
        let user = create!(User {
            name: &name,
            email: &email,
            password: &password,
            email_verified_at: laravel::now(),
        })
        .await?;
        if let Membership::In { workspace, role, .. } = &membership {
            add_member_as_operator(&operator, *workspace, user.id, *role).await?;
        }
        Ok(user)
    })
    .await?;

    info(console, &format!("Usuario {} creado (#{}).", user.email, user.id));

    Ok(0)
}

pub(super) enum Asked {
    Value(String),
    /// The answer failed the rules and nobody can retype it; the error is already printed.
    Abort,
    NoTerminal,
}

#[derive(Validate)]
struct NameRules {
    #[validate(required, max_length(255))]
    name: String,
}

#[derive(Validate)]
struct EmailRules {
    #[validate(required, email, max_length(255), unique(User::email))]
    email: String,
}

#[derive(Validate)]
struct PasswordRules {
    #[validate(bail, required, password, NotLeaked)]
    password: Password,
}

async fn ask_name(console: &mut Console) -> laravel::Result<Asked> {
    loop {
        let name = match console.ask("Nombre").await {
            Ok(name) => name,
            Err(PromptError::NonInteractive(_)) => return Ok(Asked::NoTerminal),
            Err(error) => return Err(error.into()),
        };
        let verdict = NameRules { name: name.clone() }.validate().await;

        if let Some(asked) = judge(console, verdict, name)? {
            return Ok(asked);
        }
    }
}

async fn ask_email(console: &mut Console) -> laravel::Result<Asked> {
    loop {
        let email = console.ask("Email").await?;
        let verdict = EmailRules { email: email.clone() }.validate().await;

        if let Some(asked) = judge(console, verdict, email)? {
            return Ok(asked);
        }
    }
}

pub(super) async fn ask_password(console: &mut Console, label: &str) -> laravel::Result<Asked> {
    let password = loop {
        let password = match console.password(label).await {
            Ok(password) => password,
            Err(PromptError::NonInteractive(_)) => return Ok(Asked::NoTerminal),
            Err(error) => return Err(error.into()),
        };
        let verdict = PasswordRules {
            password: Password::from(password.clone()),
        }
        .validate()
        .await;

        match judge(console, verdict, password)? {
            Some(Asked::Value(password)) => break password,
            Some(other) => return Ok(other),
            None => {}
        }
    };

    loop {
        let confirmation = console.password("Confirma la contraseña").await?;

        if confirmation == password {
            return Ok(Asked::Value(password));
        }

        if must_stop(console, "La confirmación no coincide.") {
            return Ok(Asked::Abort);
        }
    }
}

/// `Some` settles the question; `None` asks it again.
fn judge(console: &mut Console, verdict: Result<(), ValidationError>, value: String) -> laravel::Result<Option<Asked>> {
    match verdict {
        Ok(()) => Ok(Some(Asked::Value(value))),
        Err(ValidationError::Failed(error)) => Err(error),
        Err(ValidationError::Invalid(errors)) => {
            let message = errors.errors().values().flatten().next().cloned().unwrap_or_default();

            Ok(must_stop(console, &message).then_some(Asked::Abort))
        }
    }
}

/// PHP re-prompts in a terminal and aborts otherwise, as its own prompts do under tests.
fn must_stop(console: &mut Console, message: &str) -> bool {
    console.error(message);

    !console.is_interactive()
}

/// PHP's `components->info` writes to stdout, where scripts parse it; the framework's `info` goes to stderr.
pub(super) fn info(console: &mut Console, message: &str) {
    console.line(format!("  INFO  {message}"));
}

fn detail(console: &mut Console, label: &str, value: &str) {
    let used = label.chars().count() + value.chars().count();

    console.line(format!(
        "  {label} {} {value}",
        ".".repeat(78usize.saturating_sub(used).max(1))
    ));
}

enum Membership {
    None,
    In {
        workspace: u64,
        name: String,
        role: OperatorRole,
    },
}

impl Membership {
    fn label(&self) -> String {
        match self {
            Self::None => "ninguno".to_owned(),
            Self::In { name, role, .. } => format!("{name} ({})", role.as_str()),
        }
    }
}

/// PHP's `askForMembership`: every workspace by name (or none), then the role.
async fn ask_for_membership(console: &mut Console) -> laravel::Result<Membership> {
    let workspaces = list_workspaces_for_operator(&Operator::of(console)).await?;
    if workspaces.is_empty() {
        info(
            console,
            "No hay workspaces todavía: el usuario se creará sin pertenencia.",
        );

        return Ok(Membership::None);
    }

    let options = std::iter::once(Choice::new(None, "Ninguno"))
        .chain(workspaces.iter().map(|(id, name)| Choice::new(Some(*id), name.clone())));
    let Some(chosen) = console.choice("Workspace", options).await? else {
        return Ok(Membership::None);
    };
    let role = console
        .choice("Rol", OperatorRole::ALL.map(|role| Choice::new(role, role.as_str())))
        .default(OperatorRole::Member)
        .await?;
    let name = workspaces
        .into_iter()
        .find_map(|(id, name)| (id == chosen).then_some(name))
        .unwrap_or_default();

    Ok(Membership::In {
        workspace: chosen,
        name,
        role,
    })
}
