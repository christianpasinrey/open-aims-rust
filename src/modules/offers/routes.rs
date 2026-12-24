use laravel::prelude::*;

use laravel::http::middleware::{Throttle, ValidateSignature};

use super::deck::handlers as deck;
use super::{list, packages, plan, show, write};

pub fn routes(route: &mut Router) {
    route.get("/offers", list::index);
    route.post("/offers", write::store);
    route.get("/offers/{offer}", show::show);
    route.patch("/offers/{offer}", write::update);
    route.post("/offers/{offer}/send", write::deliver);
    route.post("/offers/{offer}/packages", packages::store);
    route.patch("/offers/{offer}/packages/{package}", packages::update);
    route.delete("/offers/{offer}/packages/{package}", packages::destroy);
    route.put("/offers/{offer}/packages/{package}/issues", packages::issues);
    route.post("/offers/{offer}/packages/{package}/sprint", packages::sprint);
    route.put(
        "/offers/{offer}/packages/{package}/dependencies",
        packages::dependencies,
    );

    route.get("/offers/{offer}/presentation/{deck}", deck::show);
    route.post("/offers/{offer}/presentation/{deck}/share", deck::share);
    route.delete("/offers/{offer}/presentation/share", deck::hide);

    route.get("/plan", plan::index);
    route.put("/plan/order", plan::update);
}

/// Outside the `web` group, with neither session nor CSRF: the signature is the credential.
pub fn signed(route: &mut Router) {
    route
        .post("/api/offers/{offer}/images", deck::upload)
        .middleware(ValidateSignature)
        .middleware(Throttle::per_minute(60).bucket("offer-images"));
}
