/* STRIP as a method, declared at arity 2: the option and the set of
 * characters to remove. The option is the first letter of Both, Leading or
 * Trailing.
 *
 * The second argument is a SET of characters, not a pad, as rexxref has it
 * for the built-in function's third argument. Its example with two characters
 * takes the zeros and the period off the end of 12.0000 and leaves the number
 * 12. A null set removes nothing rather than raising.
 *
 * The default set is whitespace, which is a space AND a horizontal tab, so a
 * receiver ending in a tab strips clean without naming one.
 *
 * The option's first letter is the whole of it: "Leading" and "L" are one
 * option, and what follows the letter is ignored.
 */

t = '09'x
say '['||'  ab  '~strip||']' '['||'  ab  '~strip('B')||']'
say '['||'  ab  '~strip('L')||']' '['||'  ab  '~strip('T')||']'
say '['||'  ab  '~strip('Leading')||']' '['||'  ab  '~strip('trailing')||']'
say '['||(t'ab't)~strip||']' '['||(t||'ab')~strip('L')||']'
say '['||'12.7000'~strip(,'0')||']' '['||'0012.700'~strip(,'0')||']'
say '['||'12.0000'~strip('T', '.0')||']' '['||'aabb'~strip('L', 'ab')||']'
say '['||'aXbXc'~strip('B', 'X')||']' '['||'XaXbXcX'~strip('B', 'X')||']'
say '['||'abc'~strip('B', '')||']' '['||''~strip||']' '['||'   '~strip||']'
