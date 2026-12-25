MUna.on_vault_withdrawal_fee(function(withdrawal)
    if withdrawal.has_pin or withdrawal.kind == "item" then
        return 0
    end
    return 7
end)
