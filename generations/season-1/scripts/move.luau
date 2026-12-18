local travel = {
    lorencia = { level = 50, magic_gladiator_level = 32, zen = 2000 },
    noria = { level = 50, magic_gladiator_level = 32, zen = 2000 },
}

MUna.on_command("move", function(player, command)
    if command.target then
        if player.gm_active and player:has_permission("player.move") then
            return command:allow()
        end
        return command:deny("This move requires GM mode and permission to move players.")
    end

    local rule = travel[command.destination.map]
    if not rule then
        return command:deny("Travel to this map is unavailable.")
    end
    local level = rule.level
    if player.class.key == "magic_gladiator" then
        level = rule.magic_gladiator_level
    end
    if player.level < level then
        return command:deny("You must be level " .. level .. " to travel to this map.")
    end
    if player.zen < rule.zen then
        return command:deny("You need " .. rule.zen .. " Zen to travel to this map.")
    end
    return command:allow_with_zen_cost(rule.zen)
end)
