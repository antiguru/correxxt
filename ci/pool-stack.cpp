/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* Routines for pool-stack.rex: one sends a message from a thread of the pool, and one uses half of
 * the stack that a pool thread keeps free for native code. */
#include <atomic>
#include <chrono>
#include <cstdint>
#include <thread>
#include <oorexxapi.h>

static const uintptr_t FILLED = 1024 * 1024;

static std::thread::id program_thread;
static std::atomic<bool> waiting(false);
static std::atomic<bool> released(false);

/* Waits for `flag`, for a minute at most. */
static void await(const std::atomic<bool> &flag)
{
    for (int i = 0; i < 6000 && !flag; i++)
    {
        std::this_thread::sleep_for(std::chrono::milliseconds(10));
    }
}

/* Uses stack until FILLED bytes lie between `top` and a local of the deepest call. */
static int walk(uintptr_t top)
{
    volatile char level[1024];
    level[0] = 1;
    if (top - (uintptr_t)&level[0] >= FILLED)
    {
        return level[0];
    }
    return walk(top) + level[0];
}

/* Notes the thread that the program runs on. */
RexxRoutine0(int, poolStackNote)
{
    (void)context;
    program_thread = std::this_thread::get_id();
    return 0;
}

/* Blocks until another activity calls poolStackRelease. The program's other activities then run on
 * another thread than this call, whose message to `target` stays on it. */
RexxRoutine1(RexxObjectPtr, poolStackSend, RexxObjectPtr, target)
{
    waiting = true;
    await(released);
    return context->SendMessage0(target, "RUN");
}

/* Lets poolStackSend go on, once it is waiting. */
RexxRoutine0(int, poolStackRelease)
{
    (void)context;
    await(waiting);
    released = true;
    return 0;
}

/* Fills the stack; answers 1 on another thread than the program's, 0 on that one. */
RexxRoutine0(int, poolStackFill)
{
    (void)context;
    char top = 0;
    if (walk((uintptr_t)&top) < 1)
    {
        return -1;
    }
    return std::this_thread::get_id() == program_thread ? 0 : 1;
}

static RexxRoutineEntry routines[] = {
    REXX_TYPED_ROUTINE(poolStackNote, poolStackNote),
    REXX_TYPED_ROUTINE(poolStackSend, poolStackSend),
    REXX_TYPED_ROUTINE(poolStackRelease, poolStackRelease),
    REXX_TYPED_ROUTINE(poolStackFill, poolStackFill),
    REXX_LAST_ROUTINE()
};

static RexxPackageEntry pool_stack_package_entry = {
    STANDARD_PACKAGE_HEADER
    REXX_INTERPRETER_4_0_0,
    "pool-stack",
    "1.0",
    nullptr,
    nullptr,
    routines,
    nullptr
};
OOREXX_GET_PACKAGE(pool_stack);
