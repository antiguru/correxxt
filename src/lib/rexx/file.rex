/* The File class. Spec rules: class.file.*.

   An instance keeps two strings: PATH, the path as init made it
   (r[class.file.path]), and QUALIFIEDPATH, its absolute path, worked out
   once when the instance is made (r[class.file.absolute]). Every question
   about the file system goes to a private method bound to a native entry
   point, which takes the absolute path as its first argument and does not
   look at the receiver. The private correxxt_string, on both sides, answers
   its argument as a plain string when it is one and .nil otherwise, sending
   it nothing; a string argument is read through it and, for any other
   object, through the answer of request('STRING') (r[class.index.string]).
   What a File's absolutePath answers is read as Stream~new reads it: an
   answer that is no string raises 93.938, an instance of a String subclass
   is read by its own characters, and no message is sent to the answer
   (r[class.file.absolutepath-answer]). */

::class "File" public inherit Comparable Orderable

-- r[class.file.separators], r[class.file.separators.class-side]
::method separator external "LIBRARY REXX file_separator"
::method separator class external "LIBRARY REXX file_separator"
::method pathSeparator external "LIBRARY REXX file_path_separator"
::method pathSeparator class external "LIBRARY REXX file_path_separator"

-- r[class.file.new], r[class.file.new.sends], r[class.file.string-args]
::method init
  expose path qualifiedPath
  use strict arg given, dir = .nil
  -- A File as dir is read by its absolute path, before the first
  -- separator is sent; any other dir is read as a string argument.
  if .nil \== dir then do
    if dir~isA(.File) then do
      dirText = dir~absolutePath
      if \dirText~isInstanceOf:.Object(.string) then raise syntax 93.938 array(2)
      dirText = dirText~makeString:.string
    end
    else do
      dirText = self~correxxt_string(dir)
      if .nil == dirText then dirText = self~correxxt_string(dir~request('STRING'))
      if .nil == dirText then raise syntax 88.909 array(1)
    end
  end
  separator = self~separator
  text = self~correxxt_string(given)
  if .nil == text then text = self~correxxt_string(given~request('STRING'))
  if .nil == text then raise syntax 88.909 array(1)
  -- r[class.file.windows]: Windows reads a slash as a backslash.
  if separator == '\' then text = text~changeStr('/', '\')
  -- Trailing separators go, but a path that is nothing else keeps one, and
  -- so does the root of a drive.
  size = separator~length
  if size > 0 then
    do while text~length > size & text~right(size) == separator,
        & \self~correxxt_drive_root(text, separator)
      text = text~left(text~length - size)
    end
  if .nil \== dir then do
    separator = self~separator
    if separator == '\' then dirText = dirText~changeStr('/', '\')
    size = separator~length
    if size > 0 then
      do while dirText~length > size & dirText~right(size) == separator,
          & \self~correxxt_drive_root(dirText, separator)
        dirText = dirText~left(dirText~length - size)
      end
    -- The path loses its leading separators, and one separator joins it to
    -- dir unless dir ends in one.
    separator = self~separator
    size = separator~length
    if size > 0 then do
      do while text~left(size) == separator
        text = text~substr(size + 1)
      end
      if dirText~right(size) \== separator then dirText = dirText || separator
    end
    text = dirText || text
  end
  -- r[class.file.absolute]: the empty path's absolute path is empty.
  if text == '' then absolute = ''
  else absolute = self~qualifyImpl(text)
  path = text
  qualifiedPath = absolute

-- r[class.file.path]
::attribute path get

::method string
  expose path
  use strict arg
  return path

::method makeString
  expose qualifiedPath
  use strict arg
  return qualifiedPath

-- r[class.file.absolute]
::method absolutePath
  expose qualifiedPath
  use strict arg
  return qualifiedPath

::method absoluteFile
  expose qualifiedPath
  use strict arg
  return self~class~new(qualifiedPath)

-- r[class.file.iscasesensitive]
::method isCaseSensitive
  expose qualifiedPath
  use strict arg
  return self~isCaseSensitiveImpl(qualifiedPath)

-- r[class.file.name], r[class.file.name.sends]
::method name
  expose qualifiedPath
  use strict arg
  separator = self~separator
  at = qualifiedPath~lastPos(separator)
  if at == 0 then return qualifiedPath
  return qualifiedPath~substr(at + separator~length)

-- An extension is what follows the last period of the name, unless that
-- period is its first or its last character.
::method extension
  use strict arg
  separator = self~separator
  name = self~name
  at = name~lastPos('.')
  if at <= 1 | at == name~length then return ''
  return name~substr(at + 1)

-- r[class.file.parent], r[class.file.parent.sends]
::method parent
  expose qualifiedPath
  use strict arg
  separator = self~separator
  if qualifiedPath == '' | qualifiedPath == separator then return .nil
  at = qualifiedPath~lastPos(separator)
  if at == 0 then return .nil
  if at == 1 then return separator
  if separator \== '\' then return qualifiedPath~left(at - 1)
  -- r[class.file.windows]: a drive's root, a server and a share have no
  -- parent, and a parent that is a drive, also after \\?\ or \\.\, or \\.
  -- keeps its separator.
  if self~correxxt_drive_root(qualifiedPath, separator) then return .nil
  if qualifiedPath~left(2) == '\\' then do
    if qualifiedPath~left(4) \== '\\?\' & qualifiedPath~left(4) \== '\\.\' then
      if qualifiedPath~substr(3)~countStr('\') <= 1 then return .nil
  end
  parent = qualifiedPath~left(at - 1)
  prefixed = parent~length == 6 & parent~right(1) == ':',
    & (parent~left(4) == '\\?\' | parent~left(4) == '\\.\')
  if self~correxxt_drive_root(parent'\', separator) | parent == '\\.' | prefixed then
    return parent'\'
  return parent

::method parentFile
  use strict arg
  parent = self~parent
  if .nil == parent then return .nil
  return self~class~new(parent)

-- r[class.file.exists]
::method exists
  expose qualifiedPath
  use strict arg
  return self~existsImpl(qualifiedPath)

::method isFile
  expose qualifiedPath
  use strict arg
  return self~isFileImpl(qualifiedPath)

::method isDirectory
  expose qualifiedPath
  use strict arg
  return self~isDirectoryImpl(qualifiedPath)

::method isHidden
  expose qualifiedPath
  use strict arg
  return self~isHiddenImpl(qualifiedPath)

::method length
  expose qualifiedPath
  use strict arg
  return self~lengthImpl(qualifiedPath)

::method canRead
  expose qualifiedPath
  use strict arg
  return self~canReadImpl(qualifiedPath)

::method canWrite
  expose qualifiedPath
  use strict arg
  return self~canWriteImpl(qualifiedPath)

-- r[class.file.delete], r[class.file.delete.isdirectory]
::method delete
  expose qualifiedPath
  use strict arg
  if self~isDirectory then return self~deleteDir(qualifiedPath)
  return self~deleteFile(qualifiedPath)

-- r[class.file.makedir]
::method makeDir
  expose qualifiedPath
  use strict arg
  return self~makeDirImpl(qualifiedPath)

::method makeDirs
  use strict arg
  if self~exists then return .false
  if self~makeDir then return .true
  above = self~parentFile
  if .nil \== above then do
    -- What the directory above answers plays no part: this one can be made
    -- when that one is there, whoever made it.
    above~makeDirs
    return self~makeDir
  end
  return .false

-- r[class.file.renameto], r[class.file.renameto.directory]
::method renameTo
  expose qualifiedPath
  use strict arg destination
  if \ ('' || destination~isA(.File)) then raise syntax 88.914 array('destination', 'File')
  text = destination~absolutePath
  if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  return self~renameToImpl(qualifiedPath, text)

-- r[class.file.permissions]: neither answers anything.
::method setReadOnly
  expose qualifiedPath
  use strict arg
  self~setReadOnlyImpl(qualifiedPath)

::method setWritable
  expose qualifiedPath
  use strict arg
  self~setWritableImpl(qualifiedPath)

-- r[class.file.lastmodified]: the entry point answers local civil
-- microseconds, or a sentinel for a file it cannot stat. It is compared
-- as text, since the default digits cannot hold it.
::attribute lastModified get
  expose qualifiedPath
  use strict arg
  stamp = self~getLastModifiedImpl(qualifiedPath)
  if stamp == '-999999999999999999' then return .nil
  return .DateTime~new(stamp)

-- r[class.file.lastmodified-set]: the fields of the argument, read in the
-- program's zone, which is what fullDate answers.
::attribute lastModified set
  expose qualifiedPath
  use strict arg date
  if \ ('' || date~isA(.DateTime)) then raise syntax 88.914 array('date', 'DateTime')
  -- The answer of fullDate is read by its string value, and a String
  -- subclass by its own characters (r[class.file.lastmodified-set])
  return self~setLastModifiedImpl(qualifiedPath, '' || date~fullDate)

-- r[class.file.lastaccessed], r[class.file.lastaccessed-set]
::attribute lastAccessed get
  expose qualifiedPath
  use strict arg
  stamp = self~getLastAccessedImpl(qualifiedPath)
  if stamp == '-999999999999999999' then return .nil
  return .DateTime~new(stamp)

::attribute lastAccessed set
  expose qualifiedPath
  use strict arg date
  if \ ('' || date~isA(.DateTime)) then raise syntax 88.914 array('date', 'DateTime')
  -- The answer of fullDate is read by its string value, and a String
  -- subclass by its own characters (r[class.file.lastmodified-set])
  return self~setLastAccessedImpl(qualifiedPath, '' || date~fullDate)

-- r[class.file.list]
::method list
  expose qualifiedPath
  use strict arg
  return self~listImpl(qualifiedPath)

::method listFiles
  use strict arg
  files = .nil
  entries = self~list
  if .nil \== entries then do
    kind = self~class
    files = .array~new(entries~items)
    do entry over entries
      files~append(kind~new(entry, self))
    end
  end
  return files

-- r[class.file.compareto], r[class.file.deviation.126]: an argument that is
-- no File raises before anything else is sent.
::method compareTo
  use strict arg other
  if \ ('' || other~isA(.File)) then do
    if askedForEquality(self) then return 1
    raise syntax 88.914 array('other', 'File')
  end
  caseSensitive = self~isCaseSensitive
  mine = self~absolutePath
  if \mine~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  mine = mine~makeString:.string
  theirs = other~absolutePath
  if \theirs~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  theirs = theirs~makeString:.string
  if \caseSensitive then do
    mine = mine~upper
    theirs = theirs~upper
  end
  if mine == theirs then return 0
  if mine << theirs then return -1
  return 1

-- r[class.file.hashcode]
::method hashCode
  expose qualifiedPath
  use strict arg
  -- Files that compareTo finds equal hash alike where the file system ignores case.
  if \self~isCaseSensitiveImpl(qualifiedPath) then return qualifiedPath~upper~hashCode
  return qualifiedPath~hashCode

-- Private helpers bound to native entry points.
::method correxxt_string private external "LIBRARY REXX correxxt_file_string"
-- Whether path is the root of a drive on Windows, a character, a colon and
-- the separator, as C:\ is.
::method correxxt_drive_root private
  use arg path, separator
  return separator == '\' & path~length == 3 & path~subchar(2) == ':' & path~right(1) == '\'
::method qualifyImpl private external "LIBRARY REXX file_qualify"
::method existsImpl private external "LIBRARY REXX file_exists"
::method isFileImpl private external "LIBRARY REXX file_isFile"
::method isDirectoryImpl private external "LIBRARY REXX file_isDirectory"
::method isHiddenImpl private external "LIBRARY REXX file_isHidden"
::method lengthImpl private external "LIBRARY REXX file_length"
::method canReadImpl private external "LIBRARY REXX file_can_read"
::method canWriteImpl private external "LIBRARY REXX file_can_write"
::method isCaseSensitiveImpl private external "LIBRARY REXX this_file_case_sensitive"
::method deleteDir private external "LIBRARY REXX file_delete_directory"
::method deleteFile private external "LIBRARY REXX file_delete_file"
::method makeDirImpl private external "LIBRARY REXX file_make_dir"
::method renameToImpl private external "LIBRARY REXX file_rename"
::method setReadOnlyImpl private external "LIBRARY REXX file_set_read_only"
::method setWritableImpl private external "LIBRARY REXX file_set_writable"
::method getLastModifiedImpl private external "LIBRARY REXX file_get_last_modified"
::method setLastModifiedImpl private external "LIBRARY REXX file_set_last_modified"
::method getLastAccessedImpl private external "LIBRARY REXX file_get_last_accessed"
::method setLastAccessedImpl private external "LIBRARY REXX file_set_last_accessed"
::method listImpl private external "LIBRARY REXX file_list"

-- r[class.file.iscasesensitive.class-side], r[class.file.listroots]
::method isCaseSensitive class external "LIBRARY REXX file_case_sensitive"
::method listRoots class external "LIBRARY REXX file_list_roots"

-- r[class.file.temporarypath]
::method temporaryPath class
  use strict arg
  return self~new(self~file_temporary_path)

-- r[class.file.searchpath], r[class.file.searchpath.relative],
-- r[class.file.searchpath.order]: the path is read before the name, and
-- every directory of an array path before any is searched.
::method searchPath class
  use strict arg name, path = .nil
  directories = .nil
  if arg(2, 'O') then do
    separator = self~pathSeparator
    list = value('PATH', , 'ENVIRONMENT')
  end
  else do
    list = self~correxxt_string(path)
    if .nil == list then do
      path~request('ARRAY')
      items = .nil
      if var('RESULT') then items = result
      if .nil \== items then do
        if \items~isA:.Object(.Array) then items = .nil
      end
      if .nil == items then do
        if path~isInstanceOf:.Object(.Array) then raise syntax 98.913 array(path)
        path~request('STRING')
        if var('RESULT') then list = self~correxxt_string(result)
        if .nil == list then raise syntax 98.913 array(path)
      end
    end
    if .nil \== list then do
      if list \== '' then separator = self~pathSeparator
    end
    else do
      directories = .array~new
      do item over items
        if item~isA(.File) then do
          text = item~absolutePath
          if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(2)
        end
        else do
          text = self~correxxt_string(item)
          if .nil == text then text = self~correxxt_string(item~request('STRING'))
          if .nil == text then raise syntax 88.909 array(1)
        end
        directories~append(text)
      end
    end
  end
  text = self~correxxt_string(name)
  if .nil == text then text = self~correxxt_string(name~request('STRING'))
  if .nil == text then raise syntax 88.909 array(1)
  if text == '' | text~verify('*?', 'M') > 0 then return .nil
  if .nil == directories then found = self~searchPathImpl(text, list)
  else do
    -- The entry point answers an absolute name whatever the list is.
    if directories~items == 0 then found = self~searchPathImpl(text, '')
    else do directory over directories
      found = self~searchPathImpl(text, directory)
      if .nil \== found then leave
    end
  end
  if .nil == found then return .nil
  return .File~new(found)

-- r[class.file.readchars]
::method readChars class
  use strict arg name
  if name~isA(.File) then text = name~absolutePath
  else do
    text = self~correxxt_string(name)
    if .nil == text then text = self~correxxt_string(name~request('STRING'))
  end
  if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  text = text~makeString:.string
  content = ''
  stream = .Stream~new(text)
  if stream~open('READ')~left(6) == 'READY:' then do
    size = stream~chars
    if size > 0 then content = stream~charIn(1, size)
    stream~close
  end
  return content

-- r[class.file.readlines]: a line ends at a line feed, and one carriage
-- return just before it goes with it.
::method readLines class
  use strict arg name
  if name~isA(.File) then text = name~absolutePath
  else do
    text = self~correxxt_string(name)
    if .nil == text then text = self~correxxt_string(name~request('STRING'))
  end
  if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  text = text~makeString:.string
  -- The content is read here rather than by sending readChars, which would
  -- be a message to the receiver (r[class.file.sends]).
  content = ''
  stream = .Stream~new(text)
  if stream~open('READ')~left(6) == 'READY:' then do
    size = stream~chars
    if size > 0 then content = stream~charIn(1, size)
    stream~close
  end
  lines = .array~new
  linefeed = '0a'x
  return_ = '0d'x
  do while content \== ''
    at = content~pos(linefeed)
    if at == 0 then do
      lines~append(content)
      leave
    end
    line = content~left(at - 1)
    if line~right(1) == return_ then line = line~left(line~length - 1)
    lines~append(line)
    content = content~substr(at + 1)
  end
  return lines

-- r[class.file.writechars]: the mode is checked before the name is read,
-- and the string is read last, by its string value.
::method writeChars class
  use strict arg name, string, mode = 'A'
  if arg(3, 'E') then letter = self~correxxt_write_mode(mode)
  else letter = 'A'
  if name~isA(.File) then text = name~absolutePath
  else do
    text = self~correxxt_string(name)
    if .nil == text then text = self~correxxt_string(name~request('STRING'))
  end
  if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  text = text~makeString:.string
  value = self~correxxt_string(string)
  if .nil == value then value = self~correxxt_string(string~request('STRING'))
  if .nil == value then value = string~string
  stream = .Stream~new(text)
  if letter == 'R' then opened = stream~open('WRITE REPLACE')
  else opened = stream~open('WRITE APPEND')
  if opened~left(6) \== 'READY:' then return
  -- An instance of a String subclass that `string` answers is the argument
  -- of the test, not its receiver (r[class.file.deviation.109]).
  if '' \== value then stream~charOut(value)
  stream~close

-- r[class.file.writelines], r[class.file.deviation.118],
-- r[class.file.deviation.242]: the collection, the mode and the name are
-- checked in that order.
::method writeLines class
  use strict arg name, collection, mode = 'A'
  if \ ('' || collection~isA(.OrderedCollection)) then
    raise syntax 88.914 array('collection', 'OrderedCollection')
  if arg(3, 'E') then letter = self~correxxt_write_mode(mode)
  else letter = 'A'
  if name~isA(.File) then text = name~absolutePath
  else do
    text = self~correxxt_string(name)
    if .nil == text then text = self~correxxt_string(name~request('STRING'))
  end
  if \text~isInstanceOf:.Object(.string) then raise syntax 93.938 array(1)
  text = text~makeString:.string
  items = collection~request('ARRAY')
  if .nil == items then raise syntax 98.913 array(collection)
  if \items~isA:.Object(.Array) then raise syntax 98.913 array(collection)
  content = .MutableBuffer~new
  -- The system's line end, which a replaced .endOfLine doesn't change.
  lineEnd = self~correxxt_line_end
  do i = 1 to items~size
    if \ ('' || items~hasIndex(i)) then iterate
    item = items[i]
    value = self~correxxt_string(item)
    if .nil == value then value = self~correxxt_string(item~request('STRING'))
    if .nil == value then value = item~string
    content~append(value)
    content~append(lineEnd)
  end
  stream = .Stream~new(text)
  if letter == 'R' then opened = stream~open('WRITE REPLACE')
  else opened = stream~open('WRITE APPEND')
  if opened~left(6) \== 'READY:' then return
  if content~length > 0 then stream~charOut(content~string)
  stream~close

-- r[class.file.writechars], r[class.file.deviation.183]
::method correxxt_write_mode class private
  use arg mode
  text = self~correxxt_string(mode)
  if .nil == text then text = self~correxxt_string(mode~request('STRING'))
  if .nil == text then raise syntax 88.909 array(3)
  letter = text~strip~left(1)~upper
  if letter \== 'A' & letter \== 'R' then
    raise syntax 88.916 array('mode', "'A[ppend]' or 'R[eplace]'", text)
  return letter

::method correxxt_string class private external "LIBRARY REXX correxxt_file_string"
::method correxxt_line_end class private external "LIBRARY REXX correxxt_file_line_end"
::method searchPathImpl class private external "LIBRARY REXX file_search_path_impl"
::method file_temporary_path class private external "LIBRARY REXX file_temporary_path"
-- These private methods are kept because user code
-- binds the same entry points by name, so the registry holds them anyway.
::method getSeparator class private external "LIBRARY REXX file_separator"
::method getPathSeparator class private external "LIBRARY REXX file_path_separator"
