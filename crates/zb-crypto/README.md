# zb-crypto

The symmetric cryptography of a Zigbee stack, and nothing else: AES-128,
CCM\* authenticated encryption, the Matyas-Meyer-Oseas hash with its keyed
variant, and the derivation of a link key from an install code.

`no_std`, no allocation, no `unsafe`, no dependencies. It is the cipher crate
of the `zigbee` stack of the same repository, which re-exports its two
modules, and of the repository's BLE stack.

| Module | Contents |
|---|---|
| [`aes`] | [`aes::Aes128`]: key schedule, block encryption and decryption; an optional hardware engine for encryption |
| [`crypto`] | [`crypto::ccm_encrypt`] and [`crypto::ccm_decrypt`]; [`crypto::mmo_hash`], [`crypto::hmac_mmo`]; [`crypto::crc16_x25`], [`crypto::install_code_key`] and [`crypto::install_code_with_crc`] |

## AES-128

[`aes::Aes128::new`] expands a key; `encrypt` and `decrypt` transform one
16-octet block in place. The example is the vector of FIPS 197,
appendix C.1:

```
use zb_crypto::aes::Aes128;

let key: [u8; 16] = core::array::from_fn(|i| i as u8);
let plain: [u8; 16] = core::array::from_fn(|i| i as u8 * 0x11);

let aes = Aes128::new(&key);
let mut block = plain;
aes.encrypt(&mut block);
assert_eq!(block, [0x69, 0xc4, 0xe0, 0xd8, 0x6a, 0x7b, 0x04, 0x30, 0xd8, 0xcd, 0xb7, 0x80, 0x70, 0xb4, 0xc5, 0x5a]);
aes.decrypt(&mut block);
assert_eq!(block, plain);
```

The implementation is a small table-driven one, written for code size. It
makes no claim of constant-time execution or of resistance to power
analysis.

### The hardware engine

Many radio chips have an AES block. [`aes::Aes128::with_engine`] takes an
[`aes::Engine`], a plain function `fn(&key, &mut block) -> bool` that
encrypts one block with the given key and returns `true`, or returns `false`
to decline (the engine is busy, lent to someone else). When it declines, that
block is encrypted in software from the untouched input, so an engine may
fail at any time without the caller noticing.

```
use zb_crypto::aes::{Aes128, Engine};

fn busy(_key: &[u8; 16], _block: &mut [u8; 16]) -> bool {
    false
}

let key = [7u8; 16];
let engine: Engine = busy;
let mut with_engine = [1u8; 16];
let mut in_software = [1u8; 16];
Aes128::with_engine(&key, Some(engine)).encrypt(&mut with_engine);
Aes128::new(&key).encrypt(&mut in_software);
assert_eq!(with_engine, in_software);
```

Only encryption goes to the engine. `decrypt` is always computed in
software; CCM\* and the hash need encryption only.

## CCM\*

[`crypto::ccm_encrypt`] and [`crypto::ccm_decrypt`] are CCM\* (Zigbee
specification R22, annex A) with the parameters Zigbee network and APS
security use: a 13-octet nonce and a 4-octet integrity code
([`crypto::MIC_LEN`]). Other integrity code lengths, and the modes without
encryption, are not provided.

Both work in place. `ccm_encrypt` takes a buffer whose first `len` octets
are the plaintext and which has room for the integrity code after them; it
returns the length of ciphertext plus code, or `None` if the buffer is too
short. `ccm_decrypt` takes ciphertext plus code and returns the length of
the plaintext, or `None` if the code does not match. The additional data
`aad` is authenticated and not encrypted.

```
use zb_crypto::aes::Aes128;
use zb_crypto::crypto::{ccm_decrypt, ccm_encrypt, MIC_LEN};

let key = Aes128::new(&[0x42; 16]);
let nonce = [9u8; 13];
let header = [0x08, 0x02, 0x00, 0x00];
let message = b"on";

let mut frame = [0u8; 2 + MIC_LEN];
frame[..2].copy_from_slice(message);
assert_eq!(ccm_encrypt(&key, &nonce, &header, &mut frame, 2), Some(6));
assert_ne!(&frame[..2], message);

let mut received = frame;
assert_eq!(ccm_decrypt(&key, &nonce, &header, &mut received), Some(2));
assert_eq!(&received[..2], message);

let mut forged = frame;
forged[0] ^= 1;
assert_eq!(ccm_decrypt(&key, &nonce, &header, &mut forged), None);
```

Two things the caller has to get right:

- A nonce must never be used twice with the same key. The crate has no
  state and cannot check that.
- After `ccm_decrypt` returns `None` the buffer holds the decrypted but
  unauthenticated octets. Do not use them.

## The MMO hash and install codes

[`crypto::mmo_hash`] is the Matyas-Meyer-Oseas hash built on AES-128 with a
16-octet result (R22 annex B). The message is given as a list of parts that
are hashed as if concatenated, so that a caller need not join them in a
buffer first. Messages of 8192 octets and more are not supported: the
longer padding format the specification defines for them is not
implemented.

[`crypto::hmac_mmo`] is the keyed hash on top of it, which Zigbee uses to
derive the key-transport and key-load keys from a link key.

[`crypto::install_code_key`] derives the link key of an install code: the
hash of the code followed by its CRC ([`crypto::crc16_x25`]), least
significant octet first. The function takes the code **without** the CRC and
appends the CRC itself. The example is the install code published with the
Base Device Behavior specification, also used by the crate's unit tests:

```
use zb_crypto::crypto::{crc16_x25, install_code_key};

let code = [0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16, 0xD5, 0x05];
assert_eq!(crc16_x25(&code), 0xB5C3);
assert_eq!(
    install_code_key(&code),
    [0x66, 0xB6, 0x90, 0x09, 0x81, 0xE1, 0xEE, 0x3C, 0xA4, 0x20, 0x6B, 0x6B, 0x86, 0x1C, 0x02, 0xBB]
);
```

[`crypto::install_code_with_crc`] gives the 18 octets a product prints on
its label or writes to its production log: the code and its CRC in the
order of BDB 10.1.1, the CRC least significant octet first, so that the
printed groups of four hexadecimal digits end in `C3B5` for the example:

```
use zb_crypto::crypto::install_code_with_crc;

let code = [0x83, 0xFE, 0xD3, 0x40, 0x7A, 0x93, 0x97, 0x23, 0xA5, 0xC6, 0x39, 0xB2, 0x69, 0x16, 0xD5, 0x05];
assert_eq!(install_code_with_crc(&code)[16..], [0xC3, 0xB5]);
```

And the first hash vector of the specification's annex C, a message of the
single octet `0xC0`:

```
use zb_crypto::crypto::mmo_hash;

assert_eq!(
    mmo_hash(&[&[0xC0]]),
    [0xAE, 0x3A, 0x10, 0x2A, 0x28, 0xD4, 0x3E, 0xE0, 0xD4, 0xA0, 0x9E, 0x22, 0x78, 0x8B, 0x20, 0x6C]
);
assert_eq!(mmo_hash(&[&[0xC0]]), mmo_hash(&[&[], &[0xC0], &[]]));
```

## Licence

GPL-3.0-or-later, as the rest of the repository.
