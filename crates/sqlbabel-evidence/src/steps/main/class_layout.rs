//! `class_layout`: the directories and receipt fields of one type class of a typed step.

use crate::steps::_helpers::classes::{class_dir, member_dir, members_sha256};
use crate::steps::_helpers::hashes::text_sha256;
use crate::steps::models::{ClassLayout, ClassMember};

/// Where a proof of the type class keyed `key`, whose sorted members are `members` (each operand's `(precision, scale)` and then the result's), keeps each member, and what each member's receipt must name.
pub fn class_layout(key: &str, members: &[Vec<(u8, u8)>]) -> ClassLayout {
    let key_sha256 = text_sha256(key);
    let members_sha256 = members_sha256(members);
    ClassLayout {
        dir: class_dir(&key_sha256),
        members: members
            .iter()
            .map(|types| {
                (
                    member_dir(types),
                    ClassMember {
                        types: types.clone(),
                        key_sha256: key_sha256.clone(),
                        members_sha256: members_sha256.clone(),
                    },
                )
            })
            .collect(),
        key_sha256,
    }
}
