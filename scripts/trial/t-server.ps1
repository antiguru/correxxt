$server = [IO.Pipes.NamedPipeServerStream]::new('demo', 'InOut', 1, 'Byte', 'None', 65536, 65536)
$server.WaitForConnection()
$server.Write([Text.Encoding]::ASCII.GetBytes('abcdef'), 0, 6)
Start-Sleep 2
$server.Dispose()
