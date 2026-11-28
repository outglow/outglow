use super::Mutation;

pub const MUTATIONS: &[Mutation] = &[
    Mutation {
        name: "AES: the hardware engine is not used",
        file: "aes.rs",
        old: "            if engine(&key, &mut block) {\n                *s = block;\n                return;\n            }",
        new: "            let _ = (engine, &key, &mut block);",
    },
    Mutation {
        name: "AES: a block the engine gave up on is taken as it is",
        file: "aes.rs",
        old: "            if engine(&key, &mut block) {\n                *s = block;\n                return;\n            }",
        new: "            engine(&key, &mut block);\n            *s = block;\n            return;",
    },
    Mutation {
        name: "AES: the engine is given the expanded key's wrong part",
        file: "aes.rs",
        old: "            key.copy_from_slice(&self.rk[..16]);",
        new: "            key.copy_from_slice(&self.rk[160..]);",
    },
    Mutation {
        name: "install code: the CRC printed most significant octet first",
        file: "crypto.rs",
        old: "    let crc = crc16_x25(code).to_le_bytes();\n",
        new: "    let crc = crc16_x25(code).to_be_bytes();\n",
    },
];
