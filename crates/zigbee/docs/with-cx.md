Runs `f` with the application and its view of the stack, the [`Cx`] the stack
passes to every [`Application`] method. A crate that adds methods to the stack
for its own application (`zigbee-light`'s `LightStackExt` for the lamp) reaches
the application through it, as the stack itself does.
