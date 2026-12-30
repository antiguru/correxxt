$server = [IO.Pipes.NamedPipeServerStream]::new('demo', 'InOut', 1, 'Message', 'None', 65536, 65536)
$server.WaitForConnection()
$bytes = [Text.Encoding]::ASCII.GetBytes(('x' * [int] $args[0]) + "end`r`n")
$server.Write($bytes, 0, $bytes.Length)
Start-Sleep 2
$server.Dispose()
