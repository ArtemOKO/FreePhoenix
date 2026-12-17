use freephoenix_model::{Channel, Guild, OverwriteTarget, Permissions, UserId};

/// What the account may do in a channel, by the rules in Discord's
/// documentation: the owner and administrators may do everything, for others
/// the channel changes the permissions of `@everyone`, then of their roles,
/// then of the person.
///
/// A thread has the permissions of its channel with one for writing of its own.
pub fn channel_permissions(guild: &Guild, me: UserId, channel: &Channel) -> Permissions {
    let Some(thread) = &channel.thread else {
        return own_permissions(guild, me, channel);
    };
    let parent = guild
        .channels
        .iter()
        .find(|it| Some(it.id) == channel.parent);
    let Some(parent) = parent else {
        return Permissions::NONE;
    };
    let permissions = own_permissions(guild, me, parent);
    let can_write = permissions.contains(Permissions::SEND_MESSAGES_IN_THREADS)
        && (!thread.locked || permissions.contains(Permissions::MANAGE_THREADS));
    if can_write {
        permissions | Permissions::SEND_MESSAGES
    } else {
        permissions & !Permissions::SEND_MESSAGES
    }
}

fn own_permissions(guild: &Guild, me: UserId, channel: &Channel) -> Permissions {
    if guild.owner == me {
        return Permissions::ALL;
    }
    let everyone = guild.id.everyone_role();
    let mut permissions = guild
        .roles
        .iter()
        .filter(|role| role.id == everyone || guild.my_roles.contains(&role.id))
        .fold(Permissions::NONE, |sum, role| sum | role.permissions);
    if permissions.contains(Permissions::ADMINISTRATOR) {
        return Permissions::ALL;
    }

    let mut apply = |matches: &dyn Fn(OverwriteTarget) -> bool| {
        let (mut allow, mut deny) = (Permissions::NONE, Permissions::NONE);
        for overwrite in channel.overwrites.iter().filter(|it| matches(it.target)) {
            allow |= overwrite.allow;
            deny |= overwrite.deny;
        }
        permissions = (permissions & !deny) | allow;
    };
    apply(&|target| target == OverwriteTarget::Role(everyone));
    apply(&|target| match target {
        OverwriteTarget::Role(role) => role != everyone && guild.my_roles.contains(&role),
        OverwriteTarget::User(_) => false,
    });
    apply(&|target| target == OverwriteTarget::User(me));

    // Without the right to see a channel all other rights in it mean nothing.
    if permissions.contains(Permissions::VIEW_CHANNEL) {
        permissions
    } else {
        Permissions::NONE
    }
}

#[cfg(test)]
mod tests {
    use freephoenix_model::{Overwrite, Role, RoleId};

    use super::*;
    use crate::fixtures::{ME, channel, guild, user_id};

    const VIEW: Permissions = Permissions::VIEW_CHANNEL;
    const SEND: Permissions = Permissions::SEND_MESSAGES;

    fn role(id: u64, permissions: Permissions) -> Role {
        Role {
            id: RoleId::new(id).unwrap(),
            name: format!("role {id}"),
            permissions,
            mentionable: false,
        }
    }

    fn overwrite(target: OverwriteTarget, allow: Permissions, deny: Permissions) -> Overwrite {
        Overwrite {
            target,
            allow,
            deny,
        }
    }

    fn role_target(id: u64) -> OverwriteTarget {
        OverwriteTarget::Role(RoleId::new(id).unwrap())
    }

    #[test]
    fn threads_follow_their_channel() {
        let in_threads = Permissions::SEND_MESSAGES_IN_THREADS;
        let mut guild = guild(1);
        guild.roles = vec![role(1, VIEW | in_threads)];
        let parent = channel(1, 10);
        let mut thread = crate::fixtures::thread(1, 11, 10);
        guild.channels = vec![parent, thread.clone()];
        let me = user_id(ME);
        assert_eq!(
            channel_permissions(&guild, me, &thread),
            VIEW | in_threads | SEND
        );
        if let Some(thread) = &mut thread.thread {
            thread.locked = true;
        }
        assert_eq!(channel_permissions(&guild, me, &thread), VIEW | in_threads);
        guild.channels[0].overwrites = vec![overwrite(role_target(1), Permissions::NONE, VIEW)];
        assert_eq!(channel_permissions(&guild, me, &thread), Permissions::NONE);
    }

    #[test]
    fn owner_and_administrator_may_do_everything() {
        let mut guild = guild(1);
        guild.roles = vec![role(1, Permissions::NONE)];
        let mut hidden = channel(1, 10);
        hidden.overwrites = vec![overwrite(role_target(1), Permissions::NONE, VIEW)];

        let me = user_id(ME);
        assert_eq!(channel_permissions(&guild, me, &hidden), Permissions::NONE);
        guild.roles.push(role(5, Permissions::ADMINISTRATOR));
        guild.my_roles = vec![RoleId::new(5).unwrap()];
        assert_eq!(channel_permissions(&guild, me, &hidden), Permissions::ALL);
        guild.my_roles.clear();
        guild.owner = me;
        assert_eq!(channel_permissions(&guild, me, &hidden), Permissions::ALL);
    }

    #[test]
    fn roles_that_the_account_does_not_have_are_ignored() {
        let mut guild = guild(1);
        guild.roles = vec![role(1, VIEW), role(5, SEND)];
        let channel = channel(1, 10);
        assert_eq!(channel_permissions(&guild, user_id(ME), &channel), VIEW);
    }

    #[test]
    fn closer_overwrites_win() {
        let mut guild = guild(1);
        guild.roles = vec![
            role(1, VIEW | SEND),
            role(5, Permissions::NONE),
            role(6, Permissions::NONE),
        ];
        guild.my_roles = vec![RoleId::new(5).unwrap(), RoleId::new(6).unwrap()];
        let mut channel = channel(1, 10);
        let me = user_id(ME);

        channel.overwrites = vec![overwrite(role_target(1), Permissions::NONE, SEND)];
        assert_eq!(channel_permissions(&guild, me, &channel), VIEW);

        // Among roles "allow" beats "deny", whatever their order is.
        channel
            .overwrites
            .push(overwrite(role_target(5), SEND, Permissions::NONE));
        channel
            .overwrites
            .push(overwrite(role_target(6), Permissions::NONE, SEND));
        assert_eq!(channel_permissions(&guild, me, &channel), VIEW | SEND);

        channel.overwrites.insert(
            0,
            overwrite(OverwriteTarget::User(me), Permissions::NONE, SEND),
        );
        assert_eq!(channel_permissions(&guild, me, &channel), VIEW);
    }
}
