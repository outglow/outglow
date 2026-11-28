The most [default reports](crate::stack::Application::default_reports) an
application may give, 14: every entry of the reporting table. A longer list
stops the construction of the stack with a panic instead of losing its last
entries; an application checks its own list against this constant in a
`const` assertion, so the build stops first.
