import { describe, expect, it } from 'vitest';
import { continueMarkdown } from './markdownInput';

function pressEnter(value: string) {
  return continueMarkdown(value, value.length);
}

describe('continueMarkdown', () => {
  it('increments ordered list numbers and keeps indentation', () => {
    expect(pressEnter('1. 第一项')).toMatchObject({
      value: '1. 第一项\n2. ',
      selectionStart: 10,
    });
    expect(pressEnter('  9) 第九项')?.value).toBe('  9) 第九项\n  10) ');
    expect(pressEnter('1、第一项')?.value).toBeUndefined();
  });

  it('continues unordered, task and quote lines', () => {
    expect(pressEnter('- 要点')?.value).toBe('- 要点\n- ');
    expect(pressEnter('* 要点')?.value).toBe('* 要点\n* ');
    expect(pressEnter('- [x] 已完成事项')?.value).toBe('- [x] 已完成事项\n- [ ] ');
    expect(pressEnter('> 引用内容')?.value).toBe('> 引用内容\n> ');
  });

  it('exits lists when Enter is pressed on an empty item', () => {
    expect(continueMarkdown('1. 第一项\n2. ', 10)).toEqual({
      value: '1. 第一项\n',
      selectionStart: 7,
      selectionEnd: 7,
    });
    expect(continueMarkdown('- ', 2)).toEqual({ value: '', selectionStart: 0, selectionEnd: 0 });
    expect(continueMarkdown('> ', 2)).toEqual({ value: '', selectionStart: 0, selectionEnd: 0 });
  });

  it('splits the line when Enter is pressed in the middle of an item', () => {
    const value = '1. 第一项第二行';
    const result = continueMarkdown(value, 6);
    expect(result?.value).toBe('1. 第一项\n2. 第二行');
    expect(result?.selectionStart).toBe(10);
  });

  it('leaves ordinary lines and non-collapsed selections alone', () => {
    expect(pressEnter('普通文本')).toBeNull();
    expect(continueMarkdown('1. 第一项', 2, 4)).toBeNull();
  });
});
