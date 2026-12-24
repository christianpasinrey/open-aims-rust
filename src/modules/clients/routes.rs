use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use super::portal::{home, invitation, offers, project, task};
use super::{access, list, preview, projects, show, write};
use crate::core::portal::enter_portal;

/// Registered inside the `web` group's `Authenticate` routes, for the team only: a client's contact is
/// kept out by `confine_clients`.
pub fn routes(route: &mut Router) {
    route.get("/clients", list::index);
    route.post("/clients", write::store);
    route.get("/clients/{client}", show::show);
    route.patch("/clients/{client}", write::update);
    route.post("/clients/{client}/archive", write::archive);
    route.put("/clients/{client}/projects/{project}", projects::attach);
    route.delete("/clients/{client}/projects/{project}", projects::detach);
    route
        .post("/clients/{client}/invitations", access::store)
        .middleware(Throttle::per_minute(20).bucket("client-invitations"));
    route.delete("/clients/{client}/contacts/{user}", access::destroy);
    route.post("/clients/{client}/preview", preview::store);
    route.delete("/clients/{client}/preview", preview::destroy);
}

/// Registered in the `web` group, outside the team's routes.
pub fn portal_routes(route: &mut Router) {
    route
        .middleware((
            RedirectIfAuthenticated,
            Throttle::per_minute(20).bucket("portal-invitation"),
        ))
        .group(|route| {
            route.get("/portal/invitacion/{token}", invitation::show);
            route.post("/portal/invitacion/{token}", invitation::store);
        });
    route.middleware((Authenticate, enter_portal)).group(|route| {
        route.get("/portal", home::index);
        route.get("/portal/proyectos/{slug}", project::show);
        route.get("/portal/tareas/{identifier}", task::show);
        route
            .post("/portal/tareas/{identifier}/comentarios", task::comment)
            .middleware(Throttle::per_minute(30).bucket("portal-comments"));
        crate::modules::review::routes::portal_routes(route);
        route.get("/portal/ofertas", offers::index);
        route.get("/portal/ofertas/{number}", offers::show);
        route.get("/portal/ofertas/{number}/presentacion", offers::deck);
        route
            .middleware(Throttle::per_minute(30).bucket("portal-decisions"))
            .group(|route| {
                route.post("/portal/ofertas/{number}/paquetes/{package}/aceptar", offers::accept);
                route.post("/portal/ofertas/{number}/paquetes/{package}/rechazar", offers::reject);
            });
    });
}
