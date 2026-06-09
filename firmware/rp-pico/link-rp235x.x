/* Keep the RP235x IMAGE_DEF block near the start of flash so the boot ROM can
 * discover the image. Without this, the default linker order can leave
 * .start_block after the application body, which produces a verified flash
 * write that drops straight back to USB boot.
 */
SECTIONS
{
  .start_block :
  {
    KEEP(*(.start_block));
  } > FLASH
} INSERT AFTER .vector_table;

_stext = ADDR(.start_block) + SIZEOF(.start_block);
