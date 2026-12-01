Calls `f` with the application and a [`Cx`] on the core, between steps,
and returns what `f` returns.

This is the way into the stack for the device's own events, without the core
knowing what woke the device: a button pressed is
`stack.with_app(|app, cx| app.button(cx))` in the device's loop, where
`button` is the application's own method. Inside, the application has all
of [`Cx`]: the clock, the link, its bindings, the holders of fast polling,
NV. What it changes takes effect at once; frames the core has to send
because of it go out in the next [`step`](Stack::step).

[`Cx::hold_reply`] means nothing here: there is no command to answer.
