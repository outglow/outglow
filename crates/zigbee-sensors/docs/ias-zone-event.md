Takes the events of the core that concern the zone: the link up (the
unenrolled polling, and the request of `Enroll::AutoRequest` when the CIE
is known), the answer to its Zone Enroll Request (the response, or a
Default Response or none in `ENROLL_WAIT_MS`, after which an
`AutoRequest` zone asks again later), and the outcome of the frame of its
last notification (another try while the frame did not leave).
