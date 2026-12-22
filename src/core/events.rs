/// Something that happens while Dracarys works on an answer.
pub enum Event<'a> {
    ToolCalled { name: &'a str, arguments: &'a str },
}
