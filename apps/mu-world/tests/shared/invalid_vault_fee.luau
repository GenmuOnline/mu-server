MUna.on_vault_withdrawal_fee(function(withdrawal)
    if withdrawal.level == 1 then
        return 0
    end
    return -1
end)
