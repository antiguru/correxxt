<?xml version="1.0" encoding="UTF-8"?>
<!--
  xmlToJson.xsl: turns the XML form that json.cls writes, with either schema,
  into JSON text without white space. Written for correxxt.

  The elements are matched by their local names, since the "xsd" form has a
  namespace and the "dtd" form has none.
-->
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="text" encoding="UTF-8"/>
  <xsl:strip-space elements="*"/>
  <xsl:preserve-space elements="string n j:string j:n" xmlns:j="urn:json:xml:1.0"/>

  <xsl:template match="/ | *[local-name() = 'json' or local-name() = 'value']">
    <xsl:apply-templates select="*"/>
  </xsl:template>

  <xsl:template match="*[local-name() = 'object']">
    <xsl:text>{</xsl:text>
    <xsl:for-each select="*[local-name() = 'entry']">
      <xsl:if test="position() &gt; 1">,</xsl:if>
      <xsl:apply-templates select="*[local-name() = 'n']"/>
      <xsl:text>:</xsl:text>
      <xsl:apply-templates select="*[local-name() = 'value']"/>
    </xsl:for-each>
    <xsl:text>}</xsl:text>
  </xsl:template>

  <xsl:template match="*[local-name() = 'array']">
    <xsl:text>[</xsl:text>
    <xsl:for-each select="*[local-name() = 'item']">
      <xsl:if test="position() &gt; 1">,</xsl:if>
      <xsl:apply-templates select="*"/>
    </xsl:for-each>
    <xsl:text>]</xsl:text>
  </xsl:template>

  <!-- The backslashes of a string are JSON's already. What is left to escape
       is the quote and the control characters that XML can hold. -->
  <xsl:template match="*[local-name() = 'string' or local-name() = 'n']">
    <xsl:text>"</xsl:text>
    <xsl:call-template name="escape">
      <xsl:with-param name="text" select="string(.)"/>
    </xsl:call-template>
    <xsl:text>"</xsl:text>
  </xsl:template>

  <xsl:template match="*[local-name() = 'number' or local-name() = 'boolean']">
    <xsl:value-of select="normalize-space(.)"/>
  </xsl:template>

  <xsl:template match="*[local-name() = 'null']">null</xsl:template>

  <!-- Writes TEXT, cut in halves until a piece is one character or needs no
       escape, so that a long string takes no deep recursion. -->
  <xsl:template name="escape">
    <xsl:param name="text"/>
    <xsl:variable name="length" select="string-length($text)"/>
    <xsl:choose>
      <xsl:when test="translate($text, '&quot;&#9;&#10;&#13;', '') = $text">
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
      <xsl:when test="$text = '&#9;'">\t</xsl:when>
      <xsl:when test="$text = '&#10;'">\n</xsl:when>
      <xsl:otherwise>\r</xsl:otherwise>
    </xsl:choose>
  </xsl:template>
</xsl:stylesheet>
