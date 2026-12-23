<?xml version="1.0" encoding="UTF-8"?>
<!--
  xmlToYaml.xsl: turns the XML form that yaml.cls writes, with either schema,
  into YAML text with its collections in flow style. Written for correxxt.

  The elements are matched by their local names, since the "xsd" form has a
  namespace and the "dtd" form has none.
-->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text" encoding="UTF-8"/>
  <xsl:strip-space elements="*"/>
  <xsl:preserve-space elements="scalar y:scalar" xmlns:y="urn:yaml:xml:1.0"/>

  <xsl:template match="/ | *[local-name() = 'yaml' or local-name() = 'key'
                             or local-name() = 'value' or local-name() = 'item']">
    <xsl:apply-templates select="*"/>
  </xsl:template>

  <xsl:template match="*[local-name() = 'document']">
    <xsl:if test="@yaml-version">
      <xsl:value-of select="concat('%YAML ', @yaml-version, '&#10;')"/>
    </xsl:if>
    <xsl:for-each select="*[local-name() = 'tag-directive']">
      <xsl:value-of select="concat('%TAG ', @handle, ' ', @prefix, '&#10;')"/>
    </xsl:for-each>
    <xsl:if test="@yaml-version or *[local-name() = 'tag-directive']">---&#10;</xsl:if>
    <xsl:apply-templates select="*[local-name() != 'tag-directive']"/>
    <xsl:text>&#10;</xsl:text>
  </xsl:template>

  <xsl:template name="properties">
    <xsl:if test="@anchor">
      <xsl:value-of select="concat('&amp;', @anchor, ' ')"/>
    </xsl:if>
    <xsl:if test="@tag">
      <xsl:value-of select="concat(@tag, ' ')"/>
    </xsl:if>
  </xsl:template>

  <xsl:template match="*[local-name() = 'mapping']">
    <xsl:call-template name="properties"/>
    <xsl:text>{</xsl:text>
    <xsl:if test="*[local-name() = 'merge']">
      <xsl:text>&lt;&lt;: [</xsl:text>
      <xsl:for-each select="*[local-name() = 'merge']">
        <xsl:if test="position() &gt; 1">, </xsl:if>
        <xsl:value-of select="concat('*', @anchor)"/>
      </xsl:for-each>
      <xsl:text>]</xsl:text>
      <xsl:if test="*[local-name() = 'entry']">, </xsl:if>
    </xsl:if>
    <xsl:for-each select="*[local-name() = 'entry']">
      <xsl:if test="position() &gt; 1">, </xsl:if>
      <!-- With a question mark, yaml.cls takes the word for its value. -->
      <xsl:if test="*[local-name() = 'key']/*[@type = 'bool' or @type = 'null']">? </xsl:if>
      <xsl:apply-templates select="*[local-name() = 'key']"/>
      <xsl:text> : </xsl:text>
      <xsl:apply-templates select="*[local-name() = 'value']"/>
    </xsl:for-each>
    <xsl:text>}</xsl:text>
  </xsl:template>

  <xsl:template match="*[local-name() = 'sequence']">
    <xsl:call-template name="properties"/>
    <xsl:text>[</xsl:text>
    <xsl:for-each select="*[local-name() = 'item']">
      <xsl:if test="position() &gt; 1">, </xsl:if>
      <xsl:apply-templates select="*"/>
    </xsl:for-each>
    <xsl:text>]</xsl:text>
  </xsl:template>

  <xsl:template match="*[local-name() = 'alias']">
    <xsl:value-of select="concat('*', @anchor)"/>
  </xsl:template>

  <xsl:template match="*[local-name() = 'scalar']">
    <xsl:call-template name="properties"/>
    <xsl:choose>
      <xsl:when test="@type = 'null'">null</xsl:when>
      <xsl:when test="@type and @type != 'str'">
        <xsl:value-of select="normalize-space(.)"/>
      </xsl:when>
      <xsl:otherwise>
        <xsl:text>"</xsl:text>
        <xsl:call-template name="escape">
          <xsl:with-param name="text" select="string(.)"/>
        </xsl:call-template>
        <xsl:text>"</xsl:text>
      </xsl:otherwise>
    </xsl:choose>
  </xsl:template>

  <!-- Writes TEXT, cut in halves until a piece is one character or needs no
       escape, so that a long string takes no deep recursion. -->
  <xsl:template name="escape">
    <xsl:param name="text"/>
    <xsl:variable name="length" select="string-length($text)"/>
    <xsl:choose>
      <xsl:when test="translate($text, '&quot;\&#9;&#10;&#13;', '') = $text">
        <xsl:value-of select="$text"/>
      </xsl:when>
      <xsl:when test="$length &gt; 1">
        <xsl:variable name="half" select="floor($length div 2)"/>
        <xsl:call-template name="escape">
          <xsl:with-param name="text" select="substring($text, 1, $half)"/>
        </xsl:call-template>
        <xsl:call-template name="escape">
          <xsl:with-param name="text" select="substring($text, $half + 1)"/>
        </xsl:call-template>
      </xsl:when>
      <xsl:when test="$text = '&quot;'">\"</xsl:when>
      <xsl:when test="$text = '\'">\\</xsl:when>
      <xsl:when test="$text = '&#9;'">\t</xsl:when>
      <xsl:when test="$text = '&#10;'">\n</xsl:when>
      <xsl:otherwise>\r</xsl:otherwise>
    </xsl:choose>
  </xsl:template>
</xsl:stylesheet>
