The most [default reports](crate::stack::Application::default_reports) an
application may give: 3, the entries kept for them, or with the feature
`extra-default-reports` 14, every entry of the reporting table. A longer
list stops the construction of the stack with a panic instead of losing its
last entries; an application checks its own list against this constant in a
`const` assertion, so the build stops first.
