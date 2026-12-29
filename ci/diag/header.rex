do n over .array~of(64000000, 256000000)
  do k over .array~of(' ', '0')
    do 3
      a = copies(k, n)'1'
      call time 'R'
      do j = 1 to a; leave; end
      say "n" n "["k"]" time('E')
    end
  end
end
