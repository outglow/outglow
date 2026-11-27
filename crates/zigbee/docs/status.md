A ZCL status code, as an [`Application`] returns it.

The constants are the codes the core and the lamp use:
`SUCCESS` 0x00, `FAILURE` 0x01, `MALFORMED_COMMAND` 0x80, `UNSUP_COMMAND` 0x81,
`INVALID_FIELD` 0x85, `UNSUPPORTED_ATTRIBUTE` 0x86, `INVALID_VALUE` 0x87,
`READ_ONLY` 0x88, `INSUFFICIENT_SPACE` 0x89, `NOT_FOUND` 0x8B,
`UNREPORTABLE_ATTRIBUTE` 0x8C, `INVALID_DATA_TYPE` 0x8D,
`UNSUPPORTED_CLUSTER` 0xC3. The field is public, so any other code can be
written as `Status(code)`.

It is what [`Application::check`] and [`Application::command`] return and
what the group functions of [`Cx`] answer.
