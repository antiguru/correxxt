/* A RAISE PROPAGATE RETURN in an internal routine of a method of a required
 * package is raised again in that method, at or below the trapping level:
 * the report names the required package, as its own levels do, and the line
 * of the clause it is raised again in. */
.w~new~run
::requires 'req_lib.cls'
