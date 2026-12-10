use laravel::inertia::{self, Page, props};

pub async fn login() -> Page {
    inertia::render("auth/Login", props! { canResetPassword => true, canRegister => false })
}
