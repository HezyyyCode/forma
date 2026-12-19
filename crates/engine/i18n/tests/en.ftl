-brand = Forma
title = { -brand } • Score
    .hint = Open
items = { $n ->
    [0] Empty
    [one] One item
   *[other] { $n } items
    }
player = { $name } scored { NUMBER($score) }
day = { DATE($date) } at { TIME($time) }
rate = { PERCENT($value) }
