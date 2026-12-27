# Ask a question

`PARSE PULL` waits for a line from the keyboard and puts it into a variable. `PULL` alone does the
same and turns the line into capitals, which helps when you want to compare it with something.

When this program asks, a field appears in the console below it. Type your answer there and press
Enter. *End input* tells the program that no more lines will come.

```program
say "What is your name?"
parse pull name
say "Hello," name"!"
say "And what do you like to eat?"
pull food
say food "it is."
```

```typed
Ada
soup
```

```output
What is your name?
Hello, Ada!
And what do you like to eat?
SOUP it is.
```

## Task

Write a program that asks for two numbers, each on a line of its own, and says their sum as in
`3 + 4 = 7`. Leave out the questions, so that the sum is all it says.

## Hint

You need two `PULL` instructions with two names. Text in quotes joins the numbers: `a "+" b "=" a + b`.

```input
3
4
```

```input
20
-5.5
```

```answer
pull a
pull b
say a "+" b "=" a + b
```

```settings
spec: instructions/pull.html
```
