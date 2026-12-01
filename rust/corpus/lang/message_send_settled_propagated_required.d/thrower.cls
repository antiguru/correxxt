/* The thrower of message_send_settled_propagated_required.rex: a method
   that throws and passes the condition on with THROW PROPAGATE, and one that
   only throws. */
::class t public
::method m
  do
    throw user x description 'thrown'
  catch user x
    throw propagate
  end
::method raw
  throw user x description 'raw'
