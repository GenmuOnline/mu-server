MUna.on_vault_withdrawal_fee(function(withdrawal)
    if withdrawal.level == 1 and withdrawal.has_pin == false then
        return 0
    end

    assert(withdrawal.level == 10)
    assert(withdrawal.has_pin == true)
    assert(withdrawal.default_fee_zen == 24)
    return withdrawal.default_fee_zen + 6
end)
