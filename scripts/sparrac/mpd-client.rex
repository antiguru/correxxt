-- Query the public MPD API against the fixture's dynamically allocated port.
parse arg port
m = .MPD~new
m~hostname = '127.0.0.1'
m~port = port
if m~connect <> 0 then exit 1
say m~protocol
say m~status~state
song = m~currentsong
say song~title
say song~artist
m~disconnect
::requires 'MPD'
