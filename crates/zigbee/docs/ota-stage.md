When the OTA client asks
[`Application::ota_allowed`](crate::stack::Application::ota_allowed):
`Start` before a download begins (after the server offered an image,
before the staging area is claimed), `Continue` before the first request of
each burst (the first block of a download or of a resumed one, and the
first after each rest of [`OtaPolicy`]).
