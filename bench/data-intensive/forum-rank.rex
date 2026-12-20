/* Original generated forum-activity benchmark. Not an official LDBC query. */
numeric digits 18
/* The final field consumes the whole path, including internal spaces. */
parse arg forum_limit person_limit folder
if folder = '' then exit 2

country. = 0
created. = 0
seen. = 0
weight. = 0
selected. = 0
eligible. = 0
score. = 0
printed. = 0

reader = .stream~new(folder || '/people.tbl')
reader~open('read')
people = reader~linein
do people
  parse value reader~linein with person '|' region
  country.person = region
end
reader~close

reader = .stream~new(folder || '/forums.tbl')
reader~open('read')
forums = reader~linein
do forums
  parse value reader~linein with forum '|' day
  created.forum = day
end
reader~close

/* Count each in-country member once within each eligible forum. */
reader = .stream~new(folder || '/memberships.tbl')
reader~open('read')
edges = reader~linein
do edges
  parse value reader~linein with forum '|' person
  if created.forum <= 40 | country.person \= 1 then iterate
  if seen.forum.person then iterate
  seen.forum.person = 1
  weight.forum = weight.forum + 1
end
reader~close
drop seen.

/* Bounded top-k selection. Ascending ID scan, strict improvement => stable ties. */
do forum_limit
  best_count = 0
  best_forum = 0
  do forum = 1 to forums
    if selected.forum = 0 & weight.forum > best_count then do
      best_count = weight.forum
      best_forum = forum
    end
  end
  if best_forum = 0 then leave
  selected.best_forum = 1
  say 'F' best_forum best_count
end

/* A semijoin, not one result per membership. Any selected forum qualifies an author. */
reader = .stream~new(folder || '/memberships.tbl')
reader~open('read')
edges = reader~linein
do edges
  parse value reader~linein with forum '|' person
  if selected.forum then eligible.person = 1
end
reader~close

reader = .stream~new(folder || '/posts.tbl')
reader~open('read')
posts = reader~linein
matched = 0
do posts
  parse value reader~linein with post '|' forum '|' person '|' day
  if day < 70 | selected.forum = 0 | eligible.person = 0 then iterate
  score.person = score.person + 1
  matched = matched + 1
end
reader~close
say 'M' matched

do person_limit
  best_count = 0
  best_person = 0
  do person = 1 to people
    if printed.person = 0 & score.person > best_count then do
      best_count = score.person
      best_person = person
    end
  end
  if best_person = 0 then leave
  printed.best_person = 1
  say 'P' best_person best_count
end
