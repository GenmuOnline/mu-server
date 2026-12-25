--!strict
-- Loaded only by worlds that list "welcome" in [muna].
MUna.on_starter(function(kit: StarterKit, items: Items, classes: Classes)
    if kit.class == classes.dark_lord then
        kit:add(items.ring_of_warrior_40)
        kit:add(items.ring_of_warrior_80)
    end
end)
