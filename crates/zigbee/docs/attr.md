Which attribute the core means in [`Application::read`],
[`Application::check`] and [`Application::write`].

`ep` is the endpoint, `cluster` the cluster, `id` the attribute identifier,
and `mfr` the manufacturer code of a manufacturer-specific attribute, `None`
for a standard one. The core passes only attributes that
[`Application::attributes`] listed for that `ep`, `cluster` and `mfr`.
