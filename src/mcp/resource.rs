/// A static document the client may read by URI, such as a guide.
pub trait Resource: Send + Sync {
    fn name(&self) -> &'static str;

    fn title(&self) -> &'static str;

    fn description(&self) -> &'static str;

    fn uri(&self) -> &'static str;

    fn mime_type(&self) -> &'static str;

    fn text(&self) -> String;
}
