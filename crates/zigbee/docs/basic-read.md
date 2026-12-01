Appends the value of the attribute `id` of `info`'s Basic cluster to `out`,
as [`Application::read`](crate::stack::Application::read) wants it, and
returns `SUCCESS`; for an id [`ATTRIBUTES`] does not have it appends nothing
and returns `UNSUPPORTED_ATTRIBUTE`.
