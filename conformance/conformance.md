# Correxxt conformance

- Correxxt inventory commit `168cdfe4f7766e1f6109fd59172f6607a045950f`
- ooRexx pin `7947a1041d356a885c83560ab2d565a56e4a236f` from `third_party/ooRexx`
- ooTest pin r14386

## Tracked inventories

These counts describe recorded coverage and exclusions.

- 1621 programs are listed in `differential.txt`.
- 22 programs are outside the differential in `unfiled.txt`.
- `deviations.tsv` lists 211 active and 81 withdrawn Deviations.

| Recorded built-in probe status | Names | Detail |
| --- | --- | --- |
| implemented | 84 |  |

The suite inventory groups ooTest paths by area. Test licences describe why a test
is outside the required pass set. Assertion allowances leave the test in that set.
`suite-not-run.txt` records framework exclusions on the gate host, and the groups
the gate excludes on correxxt, each with its reason.

| ooTest area | Test licences | Assertion allowances | Framework exclusions | Excluded groups |
| --- | --- | --- | --- | --- |
| Built-in functions | 0 | 9 | 0 | 0 |
| Classes | 37 | 0 | 0 | 0 |
| Concurrency | 2 | 3 | 0 | 0 |
| Directives | 0 | 3 | 0 | 0 |
| Documentation examples | 0 | 0 | 1 | 0 |
| Keywords | 6 | 34 | 0 | 0 |
| Native API | 3 | 4 | 0 | 0 |
| Other extensions | 0 | 17 | 0 | 0 |
| Platform extensions | 7 | 0 | 166 | 0 |
| Regressions | 0 | 0 | 2 | 0 |
| RexxUtil | 2 | 0 | 180 | 0 |
| Runtime and source | 4 | 2 | 0 | 0 |
| Samples | 0 | 0 | 16 | 0 |
| Streams | 2 | 0 | 0 | 0 |
| Utilities | 4 | 0 | 0 | 0 |
| ooSockets | 0 | 3 | 0 | 18 |

## Observed results

### Differential corpus

Strict differential reports cover 16 of 16 shards.
Counts describe those shards only. Programs that did not finish are among the non-matches.

| Program comparisons reported | Matching | Did not match |
| --- | --- | --- |
| 1621 | 1621 | 0 |

### ooTest suite

ooTest r14386, all groups, the run complete over 468 groups. These are per-test outcomes as recorded by the suite gate.
A test blocked at load never started. A started test can lack a final verdict.
An excluded test is outside the gate on that engine, for the reason its group's row records.

| Area | Engine | Started | Passed | Failed | Blocked in test | Started without verdict | Blocked at load | Not started | Excluded |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Built-in functions | correxxt | 5128 | 5128 | 0 | 0 | 0 | 0 | 0 | 0 |
| Built-in functions | ooRexx | 5128 | 5128 | 0 | 0 | 0 | 0 | 0 | 0 |
| Classes | correxxt | 11306 | 11269 | 37 | 0 | 0 | 0 | 0 | 0 |
| Classes | ooRexx | 11306 | 11306 | 0 | 0 | 0 | 0 | 0 | 0 |
| Concurrency | correxxt | 236 | 236 | 0 | 0 | 0 | 0 | 0 | 0 |
| Concurrency | ooRexx | 236 | 236 | 0 | 0 | 0 | 0 | 0 | 0 |
| Directives | correxxt | 467 | 467 | 0 | 0 | 0 | 0 | 0 | 0 |
| Directives | ooRexx | 467 | 467 | 0 | 0 | 0 | 0 | 0 | 0 |
| Documentation examples | correxxt | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 |
| Documentation examples | ooRexx | 2 | 2 | 0 | 0 | 0 | 0 | 1 | 0 |
| Expressions | correxxt | 2909 | 2909 | 0 | 0 | 0 | 0 | 0 | 0 |
| Expressions | ooRexx | 2909 | 2909 | 0 | 0 | 0 | 0 | 0 | 0 |
| Keywords | correxxt | 2539 | 2533 | 6 | 0 | 0 | 0 | 0 | 0 |
| Keywords | ooRexx | 2539 | 2539 | 0 | 0 | 0 | 0 | 0 | 0 |
| Native API | correxxt | 906 | 903 | 3 | 0 | 0 | 0 | 0 | 0 |
| Native API | ooRexx | 906 | 906 | 0 | 0 | 0 | 0 | 0 | 0 |
| Other | correxxt | 7 | 7 | 0 | 0 | 0 | 0 | 0 | 0 |
| Other | ooRexx | 7 | 7 | 0 | 0 | 0 | 0 | 0 | 0 |
| Other extensions | correxxt | 1702 | 1702 | 0 | 0 | 0 | 0 | 0 | 0 |
| Other extensions | ooRexx | 1702 | 1702 | 0 | 0 | 0 | 0 | 0 | 0 |
| Platform extensions | correxxt | 32 | 25 | 7 | 0 | 0 | 0 | 166 | 0 |
| Platform extensions | ooRexx | 32 | 32 | 0 | 0 | 0 | 0 | 166 | 0 |
| Regressions | correxxt | 4 | 4 | 0 | 0 | 0 | 0 | 2 | 0 |
| Regressions | ooRexx | 4 | 4 | 0 | 0 | 0 | 0 | 2 | 0 |
| RexxUtil | correxxt | 263 | 261 | 2 | 0 | 0 | 0 | 180 | 0 |
| RexxUtil | ooRexx | 263 | 263 | 0 | 0 | 0 | 0 | 180 | 0 |
| Runtime and source | correxxt | 81 | 77 | 4 | 0 | 0 | 0 | 0 | 0 |
| Runtime and source | ooRexx | 81 | 81 | 0 | 0 | 0 | 0 | 0 | 0 |
| RxSock | correxxt | 47 | 47 | 0 | 0 | 0 | 0 | 0 | 0 |
| RxSock | ooRexx | 47 | 47 | 0 | 0 | 0 | 0 | 0 | 0 |
| Samples | correxxt | 37 | 37 | 0 | 0 | 0 | 0 | 16 | 0 |
| Samples | ooRexx | 37 | 37 | 0 | 0 | 0 | 0 | 16 | 0 |
| Streams | correxxt | 284 | 284 | 0 | 0 | 0 | 0 | 0 | 0 |
| Streams | ooRexx | 284 | 284 | 0 | 0 | 0 | 0 | 0 | 0 |
| Utilities | correxxt | 78 | 74 | 4 | 0 | 0 | 0 | 0 | 0 |
| Utilities | ooRexx | 78 | 78 | 0 | 0 | 0 | 0 | 0 | 0 |
| ooSockets | correxxt | 220 | 220 | 0 | 0 | 0 | 0 | 0 | 651 |
| ooSockets | ooRexx | 825 | 825 | 0 | 0 | 0 | 0 | 46 | 0 |

## Recorded exclusions and allowances

### ooTest

| Area | Category | Reason | Rows |
| --- | --- | --- | --- |
| Built-in functions | Unspecified | assertions 117; the test compares the message text of error 40.927, whose wording is unspecified, r[conv.error.text] | 1 |
| Built-in functions | Unspecified | assertions 189-196 200; each compares ERRORTEXT's result for an error code that has a message with a text, whose wording is unspecified, r[bif.errortext.result]; the same call checks that the result is not the null string, which the rule's example checks | 1 |
| Built-in functions | Unspecified | assertions 208; the call compares ERRORTEXT's result for the code of a SYNTAX condition with a text, whose wording is unspecified, r[bif.errortext.result]; the same call checks that the result is not the null string, which the rule's example checks | 1 |
| Built-in functions | Unspecified | assertions 229-230 232 236-239 241 243-248; each compares ERRORTEXT's result for an error code that has a message with a text, whose wording is unspecified, r[conv.error.text] | 1 |
| Built-in functions | Unspecified | assertions 254-256; each compares ERRORTEXT's result for an error code that has a message with a text, whose wording is unspecified, r[conv.error.text] | 1 |
| Built-in functions | Unspecified | assertions 2725 2727 2731 2735 2737 2745; each compares the message text of error 93.941 or 93.942, whose wording is unspecified, r[conv.error.text] | 1 |
| Built-in functions | Unspecified | assertions 315; the child program compares the message text of error 93.924 with a text, whose wording is unspecified, r[conv.error.text] | 1 |
| Built-in functions | Unspecified | assertions 347 353; the first compares ERRORTEXT's result for error 97.1 with a text, the second the message text of error 40.912, whose wording is unspecified, r[conv.error.text]; the code 40.912 stays checked | 1 |
| Built-in functions | Unspecified | assertions 57 62-70 72-90 92-108 147-152 156-158; each compares ERRORTEXT's result for a number that has a message with a text, whose wording is unspecified, r[bif.errortext.result]; the same call checks that the result is not the null string, which the rule's example checks | 1 |
| Classes | Deviation 110 | after DEFINE hides TESTMETHOD, the test expects an instance made before it still to answer TESTMETHOD | 2 |
| Classes | Deviation 110 | after DEFINE replaces NEWMETHOD, the test expects an instance made before it still to answer the old method | 1 |
| Classes | Deviation 110 | the second assertion expects an instance made before a DEFINE not to have the method it adds | 1 |
| Classes | Deviation 132 | the test reads a span written with a one-digit hour and a one-digit fraction, which fromStringFormat refuses with 88.918 where ooRexx reads it | 3 |
| Classes | Deviation 132 | the test reads a span written with a one-digit hour, which fromStringFormat refuses with 88.918 where ooRexx reads it | 3 |
| Classes | Deviation 33 | line 868 expects d[x] to answer z, the newest of the three entries at x, where at answers the oldest; the other assertions pass | 1 |
| Classes | Deviation 36 | the program sets OBJECTNAME of .true, a String, which is refused | 1 |
| Classes | Deviation 4 | line 163 asserts that hasIndex("1223"~substr(2,2)) misses the indexes "22" and "2"&#124;&#124;"2"; the other assertions pass | 1 |
| Classes | Deviation 4 | line 78 asserts that coll~at("2"&#124;&#124;"2") misses the index "2"&#124;&#124;"2" built in init; the other assertions pass | 1 |
| Classes | Deviation 4 | line 89 asserts that coll["2"&#124;&#124;"2"] misses the index "2"&#124;&#124;"2" built in init; the other assertions pass | 1 |
| Classes | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over, so the last line is stdout's rather than the error report's; what the test checks of the conditions is r[class.message.result.changed]'s example | 1 |
| Classes | Deviation 44 | lines 406-409 assert that .true, .false, 1 + 0 and 2 - 2 pass the group's isInteger, which reads the oracle's integer representation through n~min | 1 |
| Classes | Deviation 44 | the group's isInteger reads the oracle's integer representation through n~min | 19 |
| Classes | Deviation 45 | the test's one assertion expects the oracle's .nil from hasItem with an index unequal to the item | 1 |
| Concurrency | Flaky | common.txt: SYSSLEEP.testGroup/TEST_SLEEP_CONCURRENT | 1 |
| Concurrency | Flaky | common.txt: SYSSLEEP.testGroup/TEST_SLEEP_DURATION | 1 |
| Concurrency | Unspecified | assertions 1211 1228 1231; each expected line is a method announcement, whose wording is that of message 101.18 or 101.19, r[conv.error.text]: the first call checks that a line of the caller's thread starts with one, and with it the order of the caller's announcements, and the other two check that the other threads' lines start with the expected blocks of them; the programs' results and the count of the caller's lines stay gated | 1 |
| Concurrency | Unspecified | assertions 282 415; conditions 356 384 as trObj~attributepool~isNil; each call checks that a sorted trace line starts with an expected one, the announcements' wording that of messages 101.18 and 101.19, r[conv.error.text], together with the clause lines; each condition picks the routine or the method form of the S and F prefix by the wording of a routine announcement or by a clause with a return, so the test picks it by whether the object has an ATTRIBUTEPOOL entry, which a line traced in a method has; the entries, the counts and the T, S and F formats stay gated | 1 |
| Concurrency | Unspecified | assertions 700; each call compares a trace line, an announcement whose wording is that of message 101.18 or 101.19, r[conv.error.text], and with it the order of the lines under option P; the CALLERSTACKFRAME and THREAD entries stay gated | 1 |
| Directives | Unspecified | assertions 602; one call compares the whole trace, so it checks the wording of the &gt;I&gt; and &lt;I&lt; announcements, messages 101.18 and 101.19, r[conv.error.text], together with the label's clause line and the order and count of the lines | 1 |
| Directives | Unspecified | assertions 84; the test compares the message text of error 25.936, whose wording is unspecified, r[conv.error.text] | 1 |
| Directives | Unspecified | assertions 87; the test compares the message text of error 25.937, whose wording is unspecified, r[conv.error.text] | 1 |
| Documentation examples | NotRun | test type DOC_EXAMPLE_NOISE_TEST | 1 |
| Keywords | Deviation 151 | assertions 2124; typed HALT unwinds the protected block and the child exits with error 4.1 | 1 |
| Keywords | Deviation 196 | assertions 345; missing NOLABEL raises 16.1 outside the CATCH | 1 |
| Keywords | Deviation 196 | assertions 364; the pending handler does not make the missing label catchable | 1 |
| Keywords | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over, so the error report comes before `replied`, the first line the test expects; the 4.901 text it compares at line 638 has wording that is unspecified, r[conv.error.text] | 1 |
| Keywords | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over, so the error report comes before `replied`, the first line the test expects; the message text it compares at its last assertion is the same as ooRexx's | 1 |
| Keywords | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over, so the error report comes before the lines the FINALLY clauses wrote; what the test checks of the clauses is r[instr.finally.order]'s example | 1 |
| Keywords | Unspecified | assertions 1336; the test compares the message text of error 99.951 for RAISE, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 1363; the test compares the message text of error 99.951 for REPLY, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 1479; the test compares the message text of error 99.951 for EXIT, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 1879; the helper looks for the words `Error 42.3` in the error notice at an interactive pause, whose words other than the code are unspecified, r[env.debugging.input.error]; the code it shows is checked by that rule's example, whose typed `say 1/0` reports 42.3; the exit status and the r=[ body] line it compares stay gated | 4 |
| Keywords | Unspecified | assertions 1879; the helper tests the wording Error 4.1 at the interactive pause, r[conv.error.text]; the status and executed clause remain checked | 1 |
| Keywords | Unspecified | assertions 1879; the helper tests the wording Error 41.1 at the interactive pause, r[conv.error.text]; the status and executed clause remain checked | 1 |
| Keywords | Unspecified | assertions 189; the helper's comparison of a method announcement, an IF and its assertion, reads the announcement's words up to the ninth, the wording of message 101.19, r[conv.error.text]; the EXPOSE clause line, its &gt;V&gt; line and the count of lines stay gated | 1 |
| Keywords | Unspecified | assertions 196; the helper's comparison of a trace line other than a method announcement checks the wording of the &gt;I&gt; and &lt;I&lt; routine announcements, messages 101.18 and 101.19, r[conv.error.text], in the same call as the clause line and the &gt;L&gt; and &gt;&gt;&gt; lines; the count of lines stays gated | 1 |
| Keywords | Unspecified | assertions 196; the helper's comparison of a trace line other than a method announcement checks the wording of the &gt;I&gt; and &lt;I&lt; routine announcements, messages 101.18 and 101.19, r[conv.error.text]; the count of lines stays gated | 1 |
| Keywords | Unspecified | assertions 196; the helper's comparison of a trace line other than a method announcement checks the wording of the notice of interactive tracing, message 101.5, r[conv.error.text], in the same call as the clause lines that show which clauses a numeric TRACE skips; the count of lines stays gated | 1 |
| Keywords | Unspecified | assertions 2131; the child resumes and prints the expected result, but its pause notice uses lowercase error, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 2131; the helper looks for the text Error 42.3 in the child's output, the wording of the error notice at an interactive pause, r[conv.error.text]; the child's exit code and the record of the clauses that ran stay gated | 8 |
| Keywords | Unspecified | assertions 430; the test compares the message text of error 98.940, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 443 453; the test compares the message text of error 33.905, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 514; only the wording of error 98.941 is unspecified, r[conv.error.text]; the code and additional information are checked independently | 1 |
| Keywords | Unspecified | assertions 528 537; only the wording of error 33.904 is unspecified, r[conv.error.text]; the numeric codes are checked independently | 1 |
| Keywords | Unspecified | assertions 531; each call compares a TRACELINE entry, which for an announcement holds the wording of message 101.18 or 101.19, r[conv.error.text], and with it the clause lines and their order; the count of trace objects and which have a target and a scope stay gated | 1 |
| Keywords | Unspecified | assertions 598; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 611; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 623; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 645 647; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text] | 1 |
| Keywords | Unspecified | assertions 662; the test compares the whole text of the error notice at an interactive pause, whose words other than the code are unspecified, r[env.debugging.input.error]; the code it shows is checked by the example of r[env.debugging.input.raise] whose typed lines THROW; the assertion that the pause goes on after the notice stays gated | 1 |
| Keywords | Unspecified | assertions 667; the test compares the whole text of the error notice at an interactive pause, whose words other than the code are unspecified, r[env.debugging.input.error]; the code it shows is checked by the example of r[env.debugging.input.raise] whose typed lines THROW; the assertion that the pause goes on after the notice stays gated | 1 |
| Keywords | Unspecified | conditions 624 as (traceObj~hasIndex('CALLERSTACKFRAME') &amp; traceObj~stackframe~name=='OHA'); the condition picks the invocation entry of routine OHA by the wording of the routine announcement, that of message 101.18, r[conv.error.text], so the test picks the line that has a CALLERSTACKFRAME entry, which the announcements carry, r[class.traceobject.entries], and whose STACKFRAME has the name OHA, r[class.stackframe.name]; the clause the STACKFRAME shows is not used because it is unspecified; the comparisons of the frames and the other assertions stay gated | 1 |
| Native API | Deviation 173 | the second and third assertions expect the oracle's false from IsString for 80+1 and 1+.1, numbers an operator made | 1 |
| Native API | Deviation 173 | the second assertion expects the oracle's false from IsString for 1, a number written as a literal | 1 |
| Native API | Deviation 85 | case 6 of detach_root_terminate calls a guarded method on an object of another interpreter instance from an UNINIT method; objects belong to their owning instance | 1 |
| Native API | Unspecified | assertions 1405; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text] | 1 |
| Native API | Unspecified | assertions 3498; the test compares the message text of error 93.984, whose wording is unspecified, r[conv.error.text]; the code stays checked at line 3497 | 1 |
| Native API | Unspecified | assertions 4002; the test compares the message text of error 4.901, whose wording is unspecified, r[conv.error.text]; the nonzero return code stays checked | 1 |
| Native API | Unspecified | assertions 4025; each compares the message text of an error 93.979 to 93.982, whose wording is unspecified, r[conv.error.text]; the code and that the condition was not thrown stay checked | 1 |
| Other extensions | Unspecified | assertions 1423; the test compares the message text of error 98.958, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 1433; the test compares the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 1446; the test compares the message text of error 98.959, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 275; the description holds the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 296 299; the message and the report hold the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 307; the description holds the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 315; the description holds the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 322; the description holds the message text of error 88.934, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 3337; the call compares the message text of error 88.941, whose wording is unspecified, r[pkg.yaml.read.errors]; the line stays checked | 1 |
| Other extensions | Unspecified | assertions 3365; the call compares the message text of error 88.941, whose wording is unspecified, r[pkg.yaml.read.errors]; the examples of that rule check that such texts are faults | 1 |
| Other extensions | Unspecified | assertions 3384 3386; each compares the message text of error 88.941, whose wording is unspecified, r[pkg.yaml.read.errors]; the line stays checked | 1 |
| Other extensions | Unspecified | assertions 3401; the test compares the message text of error 88.941, whose wording is unspecified, r[pkg.yaml.read.errors]; the line stays checked | 1 |
| Other extensions | Unspecified | assertions 341; the description holds the message text of error 88.935, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 3432; the call compares the message text of error 88.941, whose wording is unspecified, r[pkg.yaml.read.errors]; the examples of r[pkg.yaml.read.anchors] check what an anchor can be in front of | 1 |
| Other extensions | Unspecified | assertions 358-361 364; each compares a line the parser builds from the message texts of error 35 and 35.1, whose wording is unspecified, r[conv.error.text] | 1 |
| Other extensions | Unspecified | assertions 507; the test compares the inserts of error 93.989, whose wording is unspecified, r[conv.error.text]; the code stays checked | 1 |
| Other extensions | Unspecified | assertions 511; the test compares the inserts of error 93.989, whose wording is unspecified, r[conv.error.text]; the code stays checked | 1 |
| Platform extensions | Deviation 90 | SysWordexp refuses the unquoted pathname pattern * | 1 |
| Platform extensions | Environment | the test stats the C++ rxapi's socket file $XDG_RUNTIME_DIR/.ooRexx-VERSION-ARCH-USER.service, which this crate's service (own name and protocol, D7) does not create; record: corpus/suite-oracle-runs/extensions-platform-unix-rxunixsys-SysUnix.txt | 6 |
| Platform extensions | NotRun | platform windows | 166 |
| Regressions | NotRun | restrictOS line 41 | 2 |
| RexxUtil | Deviation 42 | the program the test runs calls SysFork three times before it waits, which correxxt refuses | 1 |
| RexxUtil | Deviation 42 | the program the test runs calls SysFork, which correxxt refuses | 1 |
| RexxUtil | NotRun | restrictOS line 42 | 93 |
| RexxUtil | NotRun | restrictOS line 43 | 72 |
| RexxUtil | NotRun | restrictOS line 44 | 15 |
| Runtime and source | Deviation 111 | the manager replaces NAME in the first REQUIRES message, so it is not sent a second; the test expects two | 1 |
| Runtime and source | Deviation 111 | the manager replaces NAME with an object that is not a string in every REQUIRES message; the first replacement chooses the file, so the test gets 43.901 naming the written name where it expects the 3.1 the second replacement gives | 1 |
| Runtime and source | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over, so the error report comes before `wrote`, the first line the test expects | 2 |
| Runtime and source | Unspecified | assertions 297; the call compares the 35.1 line of the error report, code and wording in one string, and the wording is unspecified, r[conv.error.text]; the line count, the word Error on the third line and exit status 221 stay gated | 1 |
| Runtime and source | Unspecified | assertions 86; each call compares one line of an error report, so it checks the wording of the 13 and 13.1 lines and of the built-in method's traceback line, r[conv.error.text], together with the clause lines and the codes; the count of lines stays gated | 1 |
| Samples | NotRun | restrictOS line 41 | 1 |
| Samples | NotRun | restrictOS line 42 | 10 |
| Samples | NotRun | restrictOS line 52 | 5 |
| Streams | Flaky | common.txt: CHAROUT.testGroup/TEST_STDOUT_START | 1 |
| Streams | Flaky | common.txt: LINEOUT.testGroup/TEST_LINE_TRANSIENT | 1 |
| Utilities | Deviation 153 | line 229 expects a compiled image with two bytes after its end to run, which is refused with 3.903; the other assertions pass | 1 |
| Utilities | Deviation 40 | a child rexx's OUTPUT and ERROR merged into one array interleave by hand-over | 1 |
| Utilities | Deviation 40 | a child rexx's stdout and stderr merged into one pipe interleave by hand-over | 1 |
| Utilities | Deviation 86 | the test expects the program, whose only call is SysWait, to start an rxapi of its own, and the daemon starts only when a program first needs it; its other assertion, that SysWait answers -1 with no child, is checked with a daemon the program started by sys_wait_after_the_api_daemon_started_answers_minus_one in src/correxxt/tests/rexxutil_process.rs | 1 |
| ooSockets | Excluded | it tests DTLS, which correxxt does not implement yet (#1970) | 1 |
| ooSockets | Excluded | it tests Network~isReachable, which correxxt does not implement yet (#2027) | 1 |
| ooSockets | Excluded | it tests RawSocket, which correxxt does not implement yet (#2027) | 1 |
| ooSockets | Excluded | it tests UnixDatagramSocket, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | it tests connections through proxies, TCPSocket~viaProxy, TLSSocket~viaProxy and Network~proxyFor, which correxxt does not implement yet (#2123) | 1 |
| ooSockets | Excluded | it tests international host names, which correxxt does not implement yet (#1954), and its test of a bad name for each class needs DTLS, which correxxt does not implement yet (#1970) | 1 |
| ooSockets | Excluded | it tests native socket handles, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | it tests online revocation checks over TLS and DTLS, which correxxt does not implement yet (#1954, #1970) | 1 |
| ooSockets | Excluded | it tests revocation lists and OCSP over TLS and DTLS, which correxxt does not implement yet (#1954, #1970), and its test TEST_A_CERTIFICATE_READ_AGAIN expects a server to serve a certificate file again after it changed, which correxxt does not do yet (#1954) | 1 |
| ooSockets | Excluded | it tests the URL class, which correxxt does not implement yet (#2027) | 1 |
| ooSockets | Excluded | it tests urgent data, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | its DTLS tests need DTLS, which correxxt does not implement yet (#1970), and its test of a UDPSocket's options compares the message text of error 88.938 | 1 |
| ooSockets | Excluded | its DTLS tests need DTLS, which correxxt does not implement yet (#1970), and its test of an untrapped HALT looks for a line of ooRexx's own package in the traceback | 1 |
| ooSockets | Excluded | its DTLS tests need DTLS, which correxxt does not implement yet (#1970), and its tests of a bad select mode expect the mode Urgent, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | its test TEST_DO_OVER reads a TCPSocket as a collection of lines, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | its test TEST_THE_OPENSSL_VERSION expects an OpenSSL version, and correxxt runs without OpenSSL (r[oosockets.tlsoptions.opensslversion]), its test TEST_OPTIONS_STRING sets TLSOptions~onlineRevocation and ocspStapling, which correxxt does not implement yet (#1954), and TEST_EXPIRED, TEST_SELF_SIGNED and TEST_WRONG_HOST compare the text of a TLS error that a peer reads | 1 |
| ooSockets | Excluded | its tests TEST_A_PAIR, TEST_A_PEER_THAT_HAS_ENDED, TEST_THE_PEERS_CREDENTIALS, TEST_ABSTRACT_NAMES and TEST_A_NULL_BYTE_ELSEWHERE test UnixSocket~pair, the peer's credentials and abstract socket names, which correxxt does not implement yet (#1954) | 1 |
| ooSockets | Excluded | its tests are left out where oosockets_test_switches answers 0, as it does in ooRexx's build and in correxxt (r[oosockets.index.test-switches]), so neither side runs one, and correxxt reads none of the delays of the address families they set (#1954); running the group with the test switches on is #2030 | 1 |
| ooSockets | Unspecified | assertions 1234; the test compares the message of error 48.3, whose code's text is unspecified, r[oosockets.index.errors.codes]; the same call checks the code and the first item of ADDITIONAL, which the example of r[oosockets.udpsocket.close] checks; that the receive ended stays gated | 1 |
| ooSockets | Unspecified | assertions 467; the test compares the message of error 48.3, whose code's text is unspecified, r[oosockets.index.errors.codes]; the items of ADDITIONAL the next assertions check are those the example of r[oosockets.dns.lookup.errors] checks, and they and the single question asked stay gated | 1 |
| ooSockets | Unspecified | assertions 563; the test compares the message text of error 88.938, whose wording is unspecified, r[conv.error.text]; the code stays checked at line 562 | 1 |

### Corpus programs outside the differential

| Program | Reason |
| --- | --- |
| lang/stream_builtin_errors.rex | A `try:` procedure here cannot catch the 93.914 the orx `command` method raises. Measured: a RAISE from any Rexx method body escapes a trap armed in a called frame, while the same raise armed in the main activation is caught and substr('abc') and 1/0 in that same procedure are both caught. Pre-existing and not a stream defect -- the stream builtins only made it reachable, since before them the call refused before any orx body ran. Runs the moment that is fixed. |
| lang/stream_append_writes_at_end.rex | Deviation 79: on an APPEND stream a write SEEK, a CHAROUT start or a LINEOUT line within the file as it was opened is refused (rexxref funct.xml, STREAM OPEN APPEND); the oracle moves the write position there. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/define_methods_runs.rex | Deviation 110: a define or delete sent to a class reaches the instances that exist already (r[class.methods.deviation.110]); the oracle copies the method table into each instance, so an instance made before the define answers C where the oracle raises 97.1. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/instance_method_after_define.rex | Deviation 110: a define or delete sent to a class reaches the instances that exist already (r[class.methods.deviation.110]); the oracle copies the method table into each instance, so an instance made before the define runs and answers the new method. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_site_method_changes.rex | Deviation 110: a define or delete sent to a class reaches the instances that exist already (r[class.methods.deviation.110]); the oracle copies the method table into each instance, so the probe of an instance made before the define reaches the defined method. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/class_behaviour_snapshot_delete.rex | Deviation 110: a define or delete sent to a class reaches the instances that exist already (r[class.methods.deviation.110]); the oracle copies the method table into each instance, so an instance made before the delete loses the deleted methods. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/date_time_conversion_refusals.rex | Deviation 165 (r[bif.date.deviation.165]): a zero byte in a date option is treated as an invalid option letter. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/sys_semaphores_unnamed.rex | Deviation 158 (r[util.syseventsem.deviation.158]): passing a handle to the wrong semaphore family returns 6. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/sys_semaphores_across_activities.rex | Deviation 158 (r[util.sysmutexsem.deviation.158]): passing a mutex to an event wait returns 6 even while the mutex is contended. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/requires_manager_rename.rex | Deviation 111 (r[class.routine.deviation.111]): a first-offer replacement selects the file to load and does not get a second offer. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/security_manager_requires_replacement.rex | Deviation 111 (r[class.routine.deviation.111]): an unreadable first-offer replacement raises 43.901 after the first offer. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/debug_call_return.rex | Deviation 182 (r[env.debugging.deviation.182]): an internal routine a line typed at a trace stop calls shows no clause and takes no stop; the oracle traces it and stops after its clauses. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/scope_debug_pause_routine.rex | Deviation 182 (r[env.debugging.deviation.182]): a routine a line typed at a trace stop calls runs untraced, and its own TRACE ?R is ignored; the oracle traces it and stops after its clauses. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/builtin_beep_accepted_arguments.rex | Whether the oracle writes the bell for an accepted BEEP call depends on the host it runs on (r[bif.beep.bell]); the calls BEEP refuses stay in lang/builtin_beep_filespec_directory_arguments.rex. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_settled_replaced.rex | Deviation 189 (r[class.message.deviation.189]): a failed send's condition object is fixed once the send is settled and has no INSTRUCTION entry; the oracle writes the INSTRUCTION of the trap or CATCH clause that takes the condition into it. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_settled_instruction.rex | Deviation 189 (r[class.message.deviation.189]): a failed send's condition object is fixed once the send is settled and has no INSTRUCTION entry; the oracle writes the INSTRUCTION of the trap or CATCH clause that takes the condition into it. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/condition_object_hash.rex | Deviation 189 (r[class.message.deviation.189]): a failed send's condition object has no INSTRUCTION entry; the oracle writes the INSTRUCTION of the trap or CATCH clause that takes the condition into it. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_errorcondition_fixed.rex | Deviation 189 (r[class.message.deviation.189]): a failed send's condition object is fixed once the send is settled, and one that fails untrapped in a started activity has its own object; the oracle writes the INSTRUCTION of a later trap or CATCH clause into it, and shares the start message's object. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_settled_propagated.rex | Deviation 189 (r[class.message.deviation.189]): a failed send that THROW PROPAGATE ended is settled with a condition object that has no INSTRUCTION entry; the oracle writes the INSTRUCTION of the trap or CATCH clause that takes the condition into it. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_settled_replaced_thrown.rex | Deviation 189 (r[class.message.deviation.189]): a failed send whose own condition is thrown is settled with a condition object that has no INSTRUCTION entry; the oracle writes the INSTRUCTION of the trap or CATCH clause that takes the condition into it. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/message_send_unsettled_later_syntax.rex | An ooRexx defect, ruled by the owner on 2026-12-09 (#1317): a send that failed with USER stays unsettled when the code that made it later takes an unrelated SYNTAX condition; the oracle (r13762 and r13878) settles the message with that SYNTAX, with or without a block or a FINALLY clause. This crate's answer is pinned by input_oracle::the_unfiled_ruled_programs_answer_as_this_crate_rules. |
| lang/debug_pause_halt_line.rex | Deviation 151 (#1215, #1509): the oracle ends at the typed NOMETHOD, while correxxt continues. licensed_divergences::the_licensed_divergences_still_diverge_exactly_as_recorded checks the complete transcript, status and stderr of each side. |
