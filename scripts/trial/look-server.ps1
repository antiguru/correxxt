param($mode, $text)
$server = [IO.Pipes.NamedPipeServerStream]::new('demo', 'InOut', 1, $mode, 'None', 65536, 65536)
$server.WaitForConnection()
$bytes = [Text.Encoding]::ASCII.GetBytes($text.Replace('/', "`r`n"))
$server.Write($bytes, 0, $bytes.Length)
Start-Sleep 2
$server.Dispose()
