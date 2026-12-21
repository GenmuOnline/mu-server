MUna.on_vault_withdrawal_fee(function(withdrawal)
    assert(withdrawal.level == 1)
    assert(withdrawal.has_pin == false)
    assert(withdrawal.default_fee_zen == 1)
    assert(withdrawal.max_zen == 2000000000)

    if withdrawal.kind == "item" then
        return 0
    end
    assert(withdrawal.kind == "zen")
    return withdrawal.default_fee_zen + 6
end)
