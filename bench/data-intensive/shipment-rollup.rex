/* Original scan and grouped rollup over pipe-delimited shipment rows.
   Fixed-point integers: cents and basis points. No official TPC dataset,
   SQL engine, refresh workload, or TPC metric is used. */
numeric digits 18
parse arg input
units. = 0
base. = 0
net. = 0
charged. = 0
discounts. = 0
rows. = 0
stream = .stream~new(input)
stream~open('read')
do while stream~lines > 0
  line = stream~linein
  parse var line shipday '|' flag '|' state '|' quantity '|' cents '|' discount '|' tax
  if shipday > 270 then iterate
  units.flag.state = units.flag.state + quantity
  base.flag.state = base.flag.state + cents
  discounted = cents * (10000 - discount)
  net.flag.state = net.flag.state + discounted
  charged.flag.state = charged.flag.state + discounted * (10000 + tax)
  discounts.flag.state = discounts.flag.state + discount
  rows.flag.state = rows.flag.state + 1
end
stream~close
do flag over .array~of('A', 'N', 'R')
  do state over .array~of('F', 'O')
    say flag state rows.flag.state units.flag.state base.flag.state ,
      net.flag.state charged.flag.state discounts.flag.state
  end
end
