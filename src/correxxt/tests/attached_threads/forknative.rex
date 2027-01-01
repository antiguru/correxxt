say AtEpoch()
if SysFork() = 0 then do
  say AtEpoch()
  exit 7
end
say SysWait() / 256
::requires 'attach' LIBRARY
