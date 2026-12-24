use laravel::prelude::*;

use super::page;

pub fn routes(route: &mut Router) {
    route.get("/changes", page::index);
}
