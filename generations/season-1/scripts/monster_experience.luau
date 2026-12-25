--!strict

-- 1.02i base experience before caps, rates and bonuses; shares are exact below 2^53.

local SHARE_PERCENT = { 100, 120, 150, 170, 190 }
local TRIO_PERCENT = { [3] = 200, [4] = 230, [5] = 260 }

-- floor(a * b / c) for whole numbers below 2^32, although a * b may pass 2^53.
local function muldiv(a: number, b: number, c: number): number
    local high = a * (b // 65536)
    local low = a * (b % 65536)
    return (high // c) * 65536 + ((high % c) * 65536 + low) // c
end

local function adjusted_base(monster: number, level: number): number
    local base = (monster + 10) * monster // 4
    if level > monster + 10 then
        return base * (monster + 10) // level
    end
    return base
end

local function high_level_extra(monster: number): number
    if monster < 65 then
        return 0
    end
    return (monster - 64) * (monster // 4)
end

-- The die is asked for only when half the total leaves room for it.
local function drawn(total: number, roll: () -> number): number
    local spread = total // 2
    if spread < 1 then
        return total
    end
    return total + roll() % spread
end

local function individual(kill: MonsterExperience): MonsterExperienceProposal
    local shares = {}
    for index, contribution in ipairs(kill.contributions) do
        local base = adjusted_base(kill.monster_level, contribution.level) + high_level_extra(kill.monster_level)
        local total = drawn(base, function()
            return kill:roll_for(contribution.recipient)
        end)
        shares[index] = {
            recipient = contribution.recipient,
            base_experience = muldiv(contribution.damage, total, kill.monster_max_life),
        }
    end
    return { shares = shares }
end

-- From level 65 a group of several swaps the extra for one that shrinks with the finisher's level.
local function party_base(kill: MonsterExperience, average: number): number
    local base = adjusted_base(kill.monster_level, average)
    if kill.monster_level >= 65 and #kill.party_members > 1 then
        -- Whole fifths keep 200 - 0.2 * level exact.
        return (5 * (base + 200) - kill.finisher_level) // 5
    end
    return base + high_level_extra(kill.monster_level)
end

local function share_percent(members: { ExperienceMember }, classes: Classes): number
    local present: { [CharacterClass]: boolean } = {}
    for _, member in ipairs(members) do
        present[member.class] = true
    end
    local trio = present[classes.dark_wizard] and present[classes.dark_knight] and present[classes.fairy_elf]
    local percent = if trio then TRIO_PERCENT[#members] else SHARE_PERCENT[#members]
    assert(percent, "a party has at most five members")
    return percent
end

local function party(kill: MonsterExperience, classes: Classes): MonsterExperienceProposal
    local members = kill.party_members
    if #members == 0 then
        return { shares = {}, party_total = 0 }
    end
    local levels = 0
    for _, member in ipairs(members) do
        levels += member.level
    end
    local total = drawn(party_base(kill, levels // #members), function()
        return kill:party_roll()
    end)
    local percent = share_percent(members, classes)
    local shares = {}
    for index, member in ipairs(members) do
        shares[index] = {
            recipient = member.recipient,
            base_experience = muldiv(total, percent * member.level, levels * 100),
        }
    end
    return { shares = shares, party_total = total }
end

MUna.on_monster_experience(function(kill, classes)
    if kill.mode == "party" then
        return party(kill, classes)
    end
    return individual(kill)
end)
